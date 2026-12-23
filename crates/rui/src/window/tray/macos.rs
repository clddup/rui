//! All AppKit objects and selectors stay on the application main thread.
use super::{Kind, MenuItem, Tray, dispatch, post};
use gpui::AsyncApp;
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject, sel,
};
use objc2_app_kit::{
    NSApplication, NSCellImagePosition, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSData, NSObject, NSSize, NSString};
use std::{
    io,
    rc::{Rc, Weak},
};

pub(super) fn main_thread() -> io::Result<MainThreadMarker> {
    MainThreadMarker::new().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "start the desktop application on the main thread",
        )
    })
}

fn image(bytes: &[u8]) -> io::Result<Retained<NSImage>> {
    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))
        .filter(|image| {
            image.isValid() && image.size().width > 0. && image.size().width == image.size().height
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "expected a valid square icon image",
            )
        })
}

/// Cargo tracks option_env! across builds. Custom profiles can enable assertions
/// in release or disable them in dev; neither should change the icon source.
pub(in crate::window) fn preview_icon() -> io::Result<()> {
    if option_env!("RUI_DEV_PREVIEW") != Some("1") {
        return Ok(());
    }
    let Some(path) = std::env::var_os("RUI_DEV_ICON") else {
        return Ok(());
    };
    let image = image(&std::fs::read(path)?)?;
    // SAFETY: the app is on the main thread and the argument is non-null.
    unsafe {
        NSApplication::sharedApplication(main_thread()?).setApplicationIconImage(Some(&image));
    }
    Ok(())
}

struct Receiver {
    app: AsyncApp,
    generation: Weak<()>,
    action: Kind,
}

define_class!(
    // SAFETY: NSObject has no additional subclassing requirements. The Rust
    // ivars are set before init and are accessed only on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Receiver]
    struct RuiTrayTarget;

    impl RuiTrayTarget {
        // SAFETY: standard target-action signature void(id, SEL, id).
        #[unsafe(method(ruiInvoke:))]
        fn invoke(&self, _: Option<&AnyObject>) {
            let receiver = self.ivars();
            let generation = receiver.generation.clone();
            let action = receiver.action.clone();
            post(&receiver.app, move |cx| {
                if generation.upgrade().is_none() { return; }
                dispatch(cx, action);
            });
        }
    }
);

/// NSMenuItem.target is weak. Releasing the receivers also invalidates
/// already queued events, even when the new menu reuses the same IDs.
#[derive(Default)]
struct Targets {
    generation: Rc<()>,
    receivers: Vec<Retained<RuiTrayTarget>>,
}

impl Targets {
    fn menu(
        &mut self,
        items: Vec<MenuItem>,
        app: &AsyncApp,
        mtm: MainThreadMarker,
        parent_disabled: bool,
    ) -> Retained<NSMenu> {
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        for item in items {
            if matches!(item.kind, Kind::Separator) {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            }
            let entry = NSMenuItem::new(mtm);
            entry.setTitle(&NSString::from_str(&item.label));
            let disabled = parent_disabled || item.disabled;
            entry.setEnabled(!disabled);
            entry.setState(isize::from(item.checked));
            if let Kind::Submenu(items) = item.kind {
                entry.setSubmenu(Some(&self.menu(items, app, mtm, disabled)));
            } else if !disabled {
                let receiver = RuiTrayTarget::alloc(mtm).set_ivars(Receiver {
                    app: app.clone(),
                    generation: Rc::downgrade(&self.generation),
                    action: item.kind,
                });
                // SAFETY: NSObject's designated initializer takes no arguments;
                // the receiver implements ruiInvoke: and outlives this menu.
                let receiver: Retained<RuiTrayTarget> = unsafe { msg_send![super(receiver), init] };
                unsafe {
                    entry.setTarget(Some(&receiver));
                    entry.setAction(Some(sel!(ruiInvoke:)));
                }
                self.receivers.push(receiver);
            }
            menu.addItem(&entry);
        }
        menu
    }
}

pub(super) struct Item {
    mtm: MainThreadMarker,
    status: Retained<NSStatusItem>,
    targets: Targets,
}

impl Item {
    pub(super) fn new(tray: Tray, app: AsyncApp) -> io::Result<Self> {
        let mtm = main_thread()?;
        let status =
            NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let mut item = Self {
            mtm,
            status,
            targets: Targets::default(),
        };
        item.replace(tray, app)?;
        Ok(item)
    }

    pub(super) fn replace(&mut self, tray: Tray, app: AsyncApp) -> io::Result<()> {
        let mtm = self.mtm;
        let button = self
            .status
            .button(mtm)
            .ok_or_else(|| io::Error::other("macOS did not provide a status bar button"))?;
        let icon = tray.icon.as_deref().map(image).transpose()?;
        if let Some(image) = &icon {
            image.setTemplate(tray.template);
            image.setSize(NSSize::new(18., 18.));
        }
        let mut targets = Targets::default();
        let menu = targets.menu(tray.items, &app, mtm, false);
        // Do not mutate the visible item until all resources are ready.
        button.setTitle(&NSString::from_str(&tray.title));
        button.setImage(icon.as_deref());
        button.setImagePosition(match (icon.is_some(), tray.title.is_empty()) {
            (false, _) => NSCellImagePosition::NoImage,
            (true, true) => NSCellImagePosition::ImageOnly,
            (true, false) => NSCellImagePosition::ImageLeft,
        });
        button.setToolTip(tray.tooltip.as_deref().map(NSString::from_str).as_deref());
        self.status.setMenu(Some(&menu));
        self.targets = targets;
        Ok(())
    }

    pub(super) fn unhide(&self) {
        let app = NSApplication::sharedApplication(self.mtm);
        if app.isHidden() {
            app.unhideWithoutActivation();
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        self.status.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}
