//! The UI owns the current menu generation. Only data and channels cross into
//! the D-Bus service; neither ksni callbacks nor registration borrow the app.
use super::{Kind, MenuItem, Tray, TrayStatus, dispatch, post};
use async_channel::{Receiver, Sender};
use gpui::{AsyncApp, Task};
use ksni::menu::{CheckmarkItem, StandardItem, SubMenu};
use std::{
    io::{self, Cursor},
    sync::{Arc, Mutex, Weak},
};

mod bus;
#[cfg(test)]
mod tests;

pub(super) struct Item {
    client: Client,
    _service: Task<()>,
    _events: Task<()>,
}

impl Item {
    pub(super) fn new(tray: Tray, app: AsyncApp) -> io::Result<Self> {
        let (client, service, events) = Client::new(tray)?;
        let executor = app.background_executor();
        let worker = executor.spawn(service.run(executor.clone()));
        let listener = app.spawn(async move |app| {
            while let Ok(event) = events.recv().await {
                post(app, move |cx| {
                    if let Some(kind) = event.current() {
                        dispatch(cx, kind);
                    }
                });
            }
        });
        Ok(Self {
            client,
            _service: worker,
            _events: listener,
        })
    }

    pub(super) fn replace(&mut self, tray: Tray, _: AsyncApp) -> io::Result<()> {
        self.client.replace(tray)
    }

    pub(super) fn status(&self) -> TrayStatus {
        *self.client.status.lock().unwrap()
    }
}

struct Client {
    generation: Arc<()>,
    updates: Sender<Arc<Content>>,
    status: Arc<Mutex<TrayStatus>>,
}

impl Client {
    fn new(tray: Tray) -> io::Result<(Self, bus::Service, Receiver<Event>)> {
        let (updates, inbox) = async_channel::bounded(1);
        let (events, listener) = async_channel::bounded(64);
        let client = Self {
            generation: Arc::new(()),
            updates,
            status: Arc::new(Mutex::new(TrayStatus::Connecting)),
        };
        let service = bus::Service {
            content: Content::new(tray, &client.generation)?,
            updates: inbox,
            events,
            status: client.status.clone(),
        };
        Ok((client, service, listener))
    }

    fn replace(&mut self, tray: Tray) -> io::Result<()> {
        // Decode before either replacing the pending update or revoking callbacks.
        let generation = Arc::new(());
        let content = Content::new(tray, &generation)?;
        self.updates
            .force_send(content)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        self.generation = generation;
        Ok(())
    }
}

struct Content {
    generation: Weak<()>,
    title: String,
    tooltip: Option<String>,
    icon: Option<ksni::Icon>,
    items: Vec<MenuItem>,
}

impl Content {
    fn new(tray: Tray, generation: &Arc<()>) -> io::Result<Arc<Self>> {
        Ok(Arc::new(Self {
            generation: Arc::downgrade(generation),
            title: tray.title,
            tooltip: tray.tooltip,
            icon: tray.icon.as_deref().map(icon).transpose()?,
            items: tray.items,
        }))
    }
}

fn icon(bytes: &[u8]) -> io::Result<ksni::Icon> {
    // Bound synchronous validation and the size of the uncompressed D-Bus pixmap.
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if image.width() != image.height() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a square PNG tray icon",
        ));
    }
    let side = image.width() as i32;
    let mut data = image.into_rgba8().into_raw();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1); // RGBA -> network-order ARGB
    }
    Ok(ksni::Icon {
        width: side,
        height: side,
        data,
    })
}

#[derive(Clone)]
struct Event {
    generation: Weak<()>,
    registration: Weak<()>,
    kind: Kind,
}

impl Event {
    fn current(self) -> Option<Kind> {
        self.generation.upgrade()?;
        self.registration.upgrade()?;
        Some(self.kind)
    }
}

struct Native {
    content: Arc<Content>,
    registration: Weak<()>,
    events: Sender<Event>,
}

impl Native {
    fn event(&self, kind: Kind) -> Event {
        Event {
            generation: self.content.generation.clone(),
            registration: self.registration.clone(),
            kind,
        }
    }

    fn menu_items(&self, items: &[MenuItem], parent_enabled: bool) -> Vec<ksni::MenuItem<Self>> {
        items
            .iter()
            .map(|item| {
                let enabled = parent_enabled && !item.disabled;
                // DBusMenu interprets single underscores as mnemonic markers.
                let label = item.label.replace('_', "__");
                match &item.kind {
                    Kind::Separator => return ksni::MenuItem::Separator,
                    Kind::Submenu(children) => {
                        return SubMenu {
                            label,
                            enabled,
                            submenu: self.menu_items(children, enabled),
                            ..Default::default()
                        }
                        .into();
                    }
                    _ => {}
                }
                // Capture the generation of the *rendered* menu. During an update
                // ksni can still call an old closure with the new Native state.
                let event = self.event(item.kind.clone());
                let activate = Box::new(move |native: &mut Native| {
                    if enabled {
                        let _ = native.events.try_send(event.clone());
                    }
                });
                if item.checked {
                    CheckmarkItem {
                        label,
                        enabled,
                        checked: true,
                        activate,
                        ..Default::default()
                    }
                    .into()
                } else {
                    StandardItem {
                        label,
                        enabled,
                        activate,
                        ..Default::default()
                    }
                    .into()
                }
            })
            .collect()
    }
}

impl ksni::Tray for Native {
    fn id(&self) -> String {
        std::env::current_exe()
            .ok()
            .and_then(|path| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "rui".into())
    }

    fn title(&self) -> String {
        self.content.title.clone()
    }

    fn icon_name(&self) -> String {
        if self.content.icon.is_some() {
            String::new()
        } else {
            "application-x-executable".into()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.content.icon.iter().cloned().collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.content.tooltip.clone().unwrap_or_else(|| self.title()),
            ..Default::default()
        }
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.events.try_send(self.event(Kind::Show));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        self.menu_items(&self.content.items, true)
    }

    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        // The bus monitor owns re-registration and checks the new host first.
        false
    }
}
