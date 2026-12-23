//! One portal session per lease: BindShortcuts is a one-shot operation.
#[cfg(test)]
mod tests;
use super::{Event, GlobalShortcut, Keystroke, Lease, Sender, io};
use ashpd::{
    Error, PortalError,
    desktop::{
        ResponseError,
        global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut},
    },
};
use futures_lite::{StreamExt, future};

fn portal_error(error: Error) -> io::Error {
    use io::ErrorKind::*;
    let kind = match error {
        Error::PortalNotFound(_) => Unsupported,
        Error::Response(ResponseError::Cancelled) | Error::Portal(PortalError::Cancelled(_)) => {
            Interrupted
        }
        Error::Portal(PortalError::NotAllowed(_)) => PermissionDenied,
        _ => Other,
    };
    io::Error::new(kind, error.to_string())
}

fn preferred(key: &Keystroke) -> String {
    let m = key.modifiers;
    let mut trigger = String::new();
    for (set, name) in [
        (m.control, "CTRL+"),
        (m.alt, "ALT+"),
        (m.shift, "SHIFT+"),
        (m.platform, "LOGO+"),
    ] {
        if set {
            trigger.push_str(name);
        }
    }
    trigger.push_str(&key.key);
    trigger
}

fn label(shortcuts: &[Shortcut], id: &str) -> Option<String> {
    shortcuts
        .iter()
        .find(|s| s.id() == id)
        .map(|s| s.trigger_description().to_owned())
        .filter(|s| !s.trim().is_empty())
}

pub(super) async fn register(
    key: &Keystroke,
    request: &GlobalShortcut,
    tx: Sender<Event>,
    app: &gpui::AsyncApp,
) -> io::Result<Lease> {
    let deadline = app
        .background_executor()
        .timer(std::time::Duration::from_secs(120));
    future::or(
        async {
            deadline.await;
            Err(io::ErrorKind::TimedOut.into())
        },
        bind(key, request, tx, app),
    )
    .await
}

async fn bind(
    key: &Keystroke,
    request: &GlobalShortcut,
    tx: Sender<Event>,
    app: &gpui::AsyncApp,
) -> io::Result<Lease> {
    // A private connection ties even an interrupted request to this one lease.
    let conn = ashpd::zbus::Connection::session()
        .await
        .map_err(|e| io::Error::new(io::ErrorKind::NotConnected, e))?;
    let portal = GlobalShortcuts::with_connection(conn)
        .await
        .map_err(portal_error)?;
    let mut owner = portal
        .receive_owner_changed()
        .await
        .map_err(io::Error::other)?;
    let mut activated = portal.receive_activated().await.map_err(portal_error)?;
    let mut changes = portal
        .receive_shortcuts_changed()
        .await
        .map_err(portal_error)?;
    let session = future::or(
        async {
            owner.next().await;
            Err(io::ErrorKind::NotConnected.into())
        },
        async {
            portal
                .create_session(Default::default())
                .await
                .map_err(portal_error)
        },
    )
    .await?;
    // ashpd serializes a Session as its object path but keeps path() private.
    let path: String = serde_json::from_value(serde_json::to_value(&session)?)?;
    // Subscribe before Bind. An owned stream bridges the consent and delivery
    // phases without a gap in which an immediate revocation could get lost.
    let signals = ashpd::zbus::Proxy::new(
        portal.connection(),
        "org.freedesktop.portal.Desktop",
        path.as_str(),
        "org.freedesktop.portal.Session",
    )
    .await
    .map_err(io::Error::other)?;
    let mut closed = signals
        .receive_signal("Closed")
        .await
        .map_err(io::Error::other)?;
    let id = request.action.clone();
    let shortcut =
        NewShortcut::new(&id, &request.description).preferred_trigger(preferred(key).as_str());
    let initial = future::or(
        async {
            future::or(
                async {
                    closed.next().await;
                },
                async {
                    owner.next().await;
                },
            )
            .await;
            Err(io::Error::from(io::ErrorKind::NotConnected))
        },
        async {
            let bound = portal
                .bind_shortcuts(&session, &[shortcut], None, Default::default())
                .await
                .and_then(|r| r.response())
                .map_err(portal_error)?;
            label(bound.shortcuts(), &id).ok_or_else(|| io::ErrorKind::PermissionDenied.into())
        },
    )
    .await?;
    let (cancel, stop) = async_channel::bounded::<()>(1);
    app.spawn(async move |app| {
        let listen = async {
            let end = async {
                future::or(
                    async {
                        closed.next().await;
                    },
                    async {
                        owner.next().await;
                    },
                )
                .await
            };
            let presses = async {
                while let Some(event) = activated.next().await {
                    if event.session_handle().as_str() == path && event.shortcut_id() == id {
                        let _ = tx.try_send(Event::Pressed);
                    }
                }
            };
            let updates = async {
                while let Some(change) = changes.next().await {
                    if change.session_handle().as_str() == path {
                        let Some(next) = label(change.shortcuts(), &id) else {
                            return;
                        };
                        if tx.send(Event::Changed(next)).await.is_err() {
                            return;
                        }
                    }
                }
            };
            future::or(end, future::or(updates, presses)).await;
        };
        future::or(
            async {
                let _ = stop.recv().await;
            },
            listen,
        )
        .await;
        drop(tx);
        let deadline = app
            .background_executor()
            .timer(std::time::Duration::from_secs(2));
        future::or(deadline, async {
            let _ = session.close().await;
        })
        .await;
    })
    .detach();
    Ok(Lease {
        label: Some(initial),
        cleanup: Some(Box::new(move || {
            cancel.close();
        })),
    })
}
