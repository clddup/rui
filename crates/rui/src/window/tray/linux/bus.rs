//! ksni's watcher_online fires *before* registration, and doesn't re-check the
//! host on reconnect. Track the watcher owner and host separately instead.
use super::{Content, Event, Kind, MenuItem, Native, TrayStatus};
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future};
use ksni::TrayMethods;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use zbus::{Connection, MatchRule, MessageStream, Proxy, fdo::DBusProxy};

pub(super) const WATCHER: &str = "org.kde.StatusNotifierWatcher";
pub(super) const PATH: &str = "/StatusNotifierWatcher";

pub(super) struct Service {
    pub(super) content: Arc<Content>,
    pub(super) updates: Receiver<Arc<Content>>,
    pub(super) events: Sender<Event>,
    pub(super) status: Arc<Mutex<TrayStatus>>,
}

impl Service {
    fn set(&self, status: TrayStatus) {
        *self.status.lock().unwrap() = status;
    }

    pub(super) async fn run(mut self, executor: gpui::BackgroundExecutor) {
        // A missing bus or a failed registration is not a window startup error.
        // Normal watcher/host changes are signal-driven, not polled.
        while let Err(status) = self.session().await {
            self.set(status);
            executor.timer(Duration::from_secs(5)).await;
        }
    }

    pub(super) async fn session(&mut self) -> Result<(), TrayStatus> {
        use TrayStatus::{NoBus, NoWatcher, Unavailable};
        let conn = Connection::session().await.map_err(|_| NoBus)?;
        let bus = DBusProxy::new(&conn).await.map_err(|_| NoBus)?;
        let watcher: Proxy<'_> = zbus::proxy::Builder::new(&conn)
            .destination(WATCHER)
            .unwrap()
            .path(PATH)
            .unwrap()
            .interface(WATCHER)
            .unwrap()
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
            .map_err(|_| Unavailable)?;
        // Subscribe before reading either state, including when the desktop
        // shell has not started yet. An owner swap invalidates the entire item.
        let mut owners = watcher
            .receive_owner_changed()
            .await
            .map_err(|_| Unavailable)?;
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(WATCHER)
            .unwrap()
            .path(PATH)
            .unwrap()
            .build();
        let mut signals = MessageStream::for_match_rule(rule, &conn, None)
            .await
            .map_err(|_| Unavailable)?;
        loop {
            let present = bus
                .name_has_owner(WATCHER.try_into().unwrap())
                .await
                .map_err(|_| NoBus)?;
            let changed = async { owners.next().await.ok_or(NoBus).map(|_| ()) };
            if !present {
                self.set(NoWatcher);
                changed.await?;
                continue;
            }
            future::or(changed, self.watch(&watcher, &mut signals)).await?;
        }
    }

    async fn watch(
        &mut self,
        watcher: &Proxy<'_>,
        signals: &mut MessageStream,
    ) -> Result<(), TrayStatus> {
        loop {
            let host = watcher
                .get_property::<bool>("IsStatusNotifierHostRegistered")
                .await
                .map_err(|_| TrayStatus::Unavailable)?;
            if !host {
                self.set(TrayStatus::NoHost);
                host_change(signals).await?;
                continue;
            }
            let lost_host = async {
                loop {
                    host_change(signals).await?;
                    if !watcher
                        .get_property::<bool>("IsStatusNotifierHostRegistered")
                        .await
                        .map_err(|_| TrayStatus::Unavailable)?
                    {
                        return Ok(());
                    }
                }
            };
            future::or(lost_host, self.register()).await?;
        }
    }

    async fn register(&mut self) -> Result<(), TrayStatus> {
        self.set(TrayStatus::Connecting);
        if let Ok(latest) = self.updates.try_recv() {
            self.content = latest;
        }
        let registration = Arc::new(());
        let native = Native {
            content: self.content.clone(),
            registration: Arc::downgrade(&registration),
            events: self.events.clone(),
        };
        let handle = Registration(native.spawn().await.map_err(|error| match error {
            ksni::Error::WontShow => TrayStatus::NoHost,
            ksni::Error::Watcher(zbus::fdo::Error::ServiceUnknown(_)) => TrayStatus::NoWatcher,
            _ => TrayStatus::Unavailable,
        })?);
        self.set(TrayStatus::Ready);
        loop {
            let next = self
                .updates
                .recv()
                .await
                .map_err(|_| TrayStatus::NotInstalled)?;
            let previous = std::mem::replace(&mut self.content, next);
            if !same_routes(&previous.items, &self.content.items, true) {
                // ksni reuses wire IDs for same-shape menus. An old Event(id)
                // must not be delivered to a different action at that index.
                self.set(TrayStatus::Connecting);
                handle.0.shutdown().await;
                return Ok(()); // watch() rechecks the host, then gets a new SNI name
            }
            handle
                .0
                .update(|tray| tray.content = self.content.clone())
                .await
                .ok_or(TrayStatus::Unavailable)?;
        }
    }
}

fn same_routes(old: &[MenuItem], new: &[MenuItem], parent_enabled: bool) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(a, b)| {
            if parent_enabled && a.disabled != b.disabled {
                return false;
            }
            match (&a.kind, &b.kind) {
                (Kind::Submenu(left), Kind::Submenu(right)) => {
                    same_routes(left, right, parent_enabled && !a.disabled)
                }
                (Kind::Action(left), Kind::Action(right)) => left == right,
                (Kind::Show, Kind::Show)
                | (Kind::Quit, Kind::Quit)
                | (Kind::Separator, Kind::Separator) => true,
                _ => false,
            }
        })
}

async fn host_change(signals: &mut MessageStream) -> Result<(), TrayStatus> {
    while let Some(Ok(message)) = signals.next().await {
        if let Some(member) = message.header().member()
            && matches!(
                member.as_str(),
                "StatusNotifierHostRegistered"
                    | "StatusNotifierHostUnregistered"
                    | "PropertiesChanged"
            )
        {
            return Ok(());
        }
    }
    Err(TrayStatus::NoBus)
}

// ksni handles don't shut down on drop. Also covers cancellation in the
// middle of an update or when GPUI removes the global during shutdown.
struct Registration(ksni::Handle<Native>);

impl Drop for Registration {
    fn drop(&mut self) {
        if !self.0.is_closed() {
            drop(self.0.shutdown());
        }
    }
}
