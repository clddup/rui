//! Exercise the real ashpd client, but never ask the user's desktop for consent.
use super::{Event, GlobalShortcut, register};
use ashpd::zbus::{
    self, Connection,
    message::Header,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
use async_channel::Sender;
use gpui::{OperatingSystem, TestAppContext};
use std::{
    collections::HashMap,
    process::Command,
    time::{Duration, Instant},
};

const ROOT: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const ACTION: &str = "toggle-panel";
const DESCRIPTION: &str = "Toggle panel";
type Options = HashMap<String, OwnedValue>;
type Binding = (String, Options);

#[test]
fn private_shortcut_portal() {
    const CHILD: &str = "RUI_TEST_PRIVATE_SHORTCUT_PORTAL";
    if std::env::var_os(CHILD).is_some() {
        assert!(
            std::env::var("DBUS_SESSION_BUS_ADDRESS")
                .unwrap()
                .starts_with("unix:")
        );
        return futures_lite::future::block_on(exercise_portal());
    }
    // A fresh process also isolates ashpd's connection cache. Bound the entire
    // exchange, including failures to receive a portal Request.Response.
    let module = module_path!().split_once("::").unwrap().1;
    let result = Command::new("dbus-run-session")
        .args(["--", "timeout", "20s"])
        .arg(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!("{module}::private_shortcut_portal"))
        .arg("--nocapture")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env(CHILD, "1")
        .status();
    match result {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("dbus-run-session not installed; skipping private portal")
        }
        result => assert!(
            result.unwrap().success(),
            "private shortcut portal failed or timed out"
        ),
    }
}

struct Portal {
    bound: Sender<(OwnedObjectPath, Vec<Binding>)>,
    closed: Sender<()>,
}

struct Session(Sender<()>);

#[zbus::interface(name = "org.freedesktop.portal.Session", crate = "ashpd::zbus")]
impl Session {
    fn close(&self) {
        self.0.try_send(()).unwrap();
    }
}

// ashpd subscribes to these paths *before* issuing the portal method call.
fn path(header: &Header<'_>, kind: &str, token: &OwnedValue) -> OwnedObjectPath {
    let sender = header
        .sender()
        .unwrap()
        .trim_start_matches(':')
        .replace('.', "_");
    let token = <&str>::try_from(token).unwrap();
    format!("{ROOT}/{kind}/{sender}/{token}")
        .try_into()
        .unwrap()
}

async fn respond(
    conn: &Connection,
    header: &Header<'_>,
    options: &Options,
    key: &str,
    value: Value<'_>,
) -> OwnedObjectPath {
    let request = path(header, "request", &options["handle_token"]);
    conn.emit_signal(
        header.sender().map(|s| s.as_str()),
        request.as_str(),
        "org.freedesktop.portal.Request",
        "Response",
        &(0_u32, HashMap::from([(key, value)])),
    )
    .await
    .unwrap();
    request
}

fn shortcut(
    id: &'static str,
    trigger: &'static str,
) -> (&'static str, HashMap<&'static str, Value<'static>>) {
    (
        id,
        HashMap::from([
            ("description", Value::from(DESCRIPTION)),
            ("trigger_description", Value::from(trigger)),
        ]),
    )
}

#[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts", crate = "ashpd::zbus")]
impl Portal {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    async fn create_session(
        &self,
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> OwnedObjectPath {
        let session = path(&header, "session", &options["session_handle_token"]);
        conn.object_server()
            .at(session.clone(), Session(self.closed.clone()))
            .await
            .unwrap();
        respond(
            conn,
            &header,
            &options,
            "session_handle",
            Value::from(session.as_str()),
        )
        .await
    }

    async fn bind_shortcuts(
        &self,
        session: OwnedObjectPath,
        shortcuts: Vec<Binding>,
        _parent_window: &str,
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> OwnedObjectPath {
        let request = path(&header, "request", &options["handle_token"]);
        match shortcuts[0].0.as_str() {
            "closed" => {
                conn.emit_signal(
                    None::<&str>,
                    session.as_str(),
                    "org.freedesktop.portal.Session",
                    "Closed",
                    &(Options::new(),),
                )
                .await
                .unwrap();
                return request;
            }
            "vanished" => {
                conn.release_name("org.freedesktop.portal.Desktop")
                    .await
                    .unwrap();
                return request;
            }
            "cancelled" => {
                conn.emit_signal(
                    header.sender().map(|s| s.as_str()),
                    request.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(1_u32, Options::new()),
                )
                .await
                .unwrap();
                return request;
            }
            _ => (),
        }
        self.bound.try_send((session, shortcuts)).unwrap();
        let assigned = vec![shortcut("unrelated", "Other"), shortcut(ACTION, "Super+K")];
        respond(conn, &header, &options, "shortcuts", Value::from(assigned)).await
    }
}

fn pump(app: &TestAppContext, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    loop {
        app.run_until_parked();
        if ready() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "portal event timed out"
        );
        std::thread::yield_now();
    }
}

async fn exercise_portal() {
    let (bound, bindings) = async_channel::bounded(1);
    let (closed, closes) = async_channel::bounded(1);
    let portal = zbus::connection::Builder::session()
        .unwrap()
        .serve_at(ROOT, Portal { bound, closed })
        .unwrap()
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .build()
        .await
        .unwrap();
    let app = TestAppContext::single();
    let request = GlobalShortcut::new("ctrl-alt-k", ACTION).description(DESCRIPTION);
    let key = request.parse(OperatingSystem::Linux).unwrap();
    let (tx, events) = async_channel::bounded(8);
    let lease = register(&key, &request, tx, &app.to_async()).await.unwrap();
    assert_eq!(lease.label.as_deref(), Some("Super+K"));
    let (session, shortcuts) = bindings.try_recv().unwrap();
    assert_eq!(shortcuts.len(), 1);
    let (id, options) = &shortcuts[0];
    assert_eq!(id, ACTION);
    assert_eq!(
        <&str>::try_from(&options["description"]).unwrap(),
        DESCRIPTION
    );
    assert_eq!(
        <&str>::try_from(&options["preferred_trigger"]).unwrap(),
        "CTRL+ALT+k"
    );

    let foreign = OwnedObjectPath::try_from("/other/session").unwrap();
    for (path, id) in [
        (&foreign, ACTION),
        (&session, "unrelated"),
        (&session, ACTION),
    ] {
        portal
            .emit_signal(
                None::<&str>,
                ROOT,
                INTERFACE,
                "Activated",
                &(path, id, 1_u64, Options::new()),
            )
            .await
            .unwrap();
    }
    pump(&app, || !events.is_empty());
    assert!(matches!(events.try_recv(), Ok(Event::Pressed)));
    for (path, key) in [(&foreign, "Invalid"), (&session, "Super+M")] {
        let changed = vec![shortcut("unrelated", "Other"), shortcut(ACTION, key)];
        portal
            .emit_signal(
                None::<&str>,
                ROOT,
                INTERFACE,
                "ShortcutsChanged",
                &(path, changed),
            )
            .await
            .unwrap();
    }
    pump(&app, || !events.is_empty());
    assert!(matches!(events.try_recv(), Ok(Event::Changed(label)) if label == "Super+M"));
    assert!(closes.is_empty());
    drop(lease);
    pump(&app, || !closes.is_empty() && events.is_closed());
    assert!(events.is_empty());
    use std::io::ErrorKind;
    for (action, expected) in [
        ("cancelled", ErrorKind::Interrupted),
        ("closed", ErrorKind::NotConnected),
        ("vanished", ErrorKind::NotConnected),
    ] {
        let request = GlobalShortcut::new("ctrl-alt-k", action);
        let (tx, _) = async_channel::bounded(1);
        let error = register(&key, &request, tx, &app.to_async())
            .await
            .err()
            .unwrap();
        assert_eq!(error.kind(), expected, "{action}: {error}");
    }
    app.quit();
}
