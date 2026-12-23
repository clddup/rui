use super::*;
use crate::window::Menu;
use bus::{PATH, WATCHER};
use futures_lite::future;
use ksni::Tray as _;
use std::{
    collections::HashMap,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use zbus::{Connection, Proxy, zvariant::OwnedValue};

fn png(height: u32) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(1, height, image::Rgba([1, 2, 3, 4]))
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

#[test]
fn only_latest_valid_update_survives() {
    let (mut client, service, _) = Client::new(Tray::new("Start")).unwrap();
    let registration = Arc::new(());
    let original = Native {
        content: service.content.clone(),
        events: service.events.clone(),
        registration: Arc::downgrade(&registration),
    };
    assert_eq!(original.icon_name(), "application-x-executable");
    let old = original.event(Kind::Quit);
    client.replace(Tray::new("Skipped")).unwrap();
    client.replace(Tray::new("Last").icon(png(1))).unwrap();
    assert!(old.current().is_none());
    for bad in [vec![1, 2], png(2)] {
        let error = client.replace(Tray::new("Invalid").icon(bad)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
    let current = Native {
        content: service.updates.try_recv().unwrap(),
        ..original
    };
    assert!(service.updates.is_empty());
    assert_eq!(current.title(), "Last");
    assert_eq!(current.icon_name(), "");
    assert_eq!(current.icon_pixmap()[0].data, [4, 1, 2, 3]);
    let event = current.event(Kind::Show);
    assert!(matches!(event.clone().current(), Some(Kind::Show)));
    drop(client);
    assert!(event.current().is_none());
}

#[test]
fn stale_menu_closure_does_not_adopt_a_new_generation() {
    let tray = Tray::new("App").menu([MenuItem::action("Run", "run")]);
    let (mut client, service, events) = Client::new(tray.clone()).unwrap();
    let registration = Arc::new(());
    let mut native = Native {
        content: service.content,
        events: service.events,
        registration: Arc::downgrade(&registration),
    };
    let ksni::MenuItem::Standard(entry) = native.menu().remove(0) else {
        panic!()
    };
    client.replace(tray).unwrap();
    native.content = service.updates.try_recv().unwrap();
    (entry.activate)(&mut native);
    assert!(events.try_recv().unwrap().current().is_none());
}

// Re-exec just this test. Never acquire the watcher name on the developer's
// session bus, or mutate the process environment while other tests are running.
#[test]
fn isolated_session_bus() {
    const CHILD: &str = "RUI_TEST_PRIVATE_TRAY_BUS";
    match std::env::var(CHILD).as_deref() {
        Ok("missing") => {
            let (_client, mut service, _) = Client::new(Tray::new("App")).unwrap();
            assert_eq!(future::block_on(service.session()), Err(TrayStatus::NoBus));
        }
        Ok("private") => {
            assert!(
                std::env::var("DBUS_SESSION_BUS_ADDRESS")
                    .unwrap()
                    .starts_with("unix:")
            );
            future::block_on(exercise_bus());
        }
        _ => {
            let binary = std::env::current_exe().unwrap();
            let module = module_path!().split_once("::").unwrap().1;
            let test = format!("{module}::isolated_session_bus");
            let args = ["--exact", &test, "--nocapture"];
            let missing = Command::new(&binary)
                .args(args)
                .env(CHILD, "missing")
                .env(
                    "DBUS_SESSION_BUS_ADDRESS",
                    "unix:path=/dev/null/rui-missing-bus",
                )
                .status()
                .unwrap();
            assert!(missing.success());
            let result = Command::new("dbus-run-session")
                .args(["--", "timeout", "20s"])
                .arg(binary)
                .args(args)
                .env_remove("DBUS_SESSION_BUS_ADDRESS")
                .env(CHILD, "private")
                .status();
            match result {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    eprintln!("dbus-run-session not installed; skipping private bus")
                }
                result => assert!(result.unwrap().success()),
            }
        }
    }
}

struct Watcher {
    host: Arc<AtomicBool>,
    registrations: Sender<String>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str) {
        self.registrations.try_send(service.into()).unwrap();
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        self.host.load(Ordering::SeqCst)
    }
}

async fn wait(client: &Client, expected: TrayStatus) {
    let start = Instant::now();
    loop {
        let actual = *client.status.lock().unwrap();
        if actual == expected {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "expected {expected:?}, got {actual:?}"
        );
        future::yield_now().await;
    }
}

async fn item<'a>(conn: &Connection, name: &'a str) -> Proxy<'a> {
    zbus::proxy::Builder::new(conn)
        .destination(name)
        .unwrap()
        .path("/StatusNotifierItem")
        .unwrap()
        .interface("org.kde.StatusNotifierItem")
        .unwrap()
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .unwrap()
}

fn nested(entry: MenuItem) -> Tray {
    Tray::new("App").menu([
        MenuItem::submenu(Menu::new("More").items([entry])),
        MenuItem::submenu(Menu::new("Disabled").items([MenuItem::quit("Quit")])).disabled(true),
    ])
}

async fn exercise_bus() {
    let tray = nested(MenuItem::action("Act_now", "act").checked(true));
    let (mut client, mut service, events) = Client::new(tray).unwrap();
    let (registrations, registered) = async_channel::bounded(8);
    let host = Arc::new(AtomicBool::new(false));
    let conn = zbus::connection::Builder::session()
        .unwrap()
        .method_timeout(Duration::from_secs(3))
        .serve_at(
            PATH,
            Watcher {
                host: host.clone(),
                registrations,
            },
        )
        .unwrap()
        .build()
        .await
        .unwrap();
    let test = async {
        wait(&client, TrayStatus::NoWatcher).await;
        conn.request_name(WATCHER).await.unwrap();
        wait(&client, TrayStatus::NoHost).await;
        set_host(&conn, &host, true).await;
        wait(&client, TrayStatus::Ready).await;
        let first = registered.try_recv().unwrap();
        let old = Proxy::new(&conn, first.as_str(), "/MenuBar", "com.canonical.dbusmenu")
            .await
            .unwrap();
        let id = menu_events(&old, &events).await;
        client.replace(nested(MenuItem::quit("Quit"))).unwrap();
        let name = registered.recv().await.unwrap();
        wait(&client, TrayStatus::Ready).await;
        assert_ne!(first, name);
        // Replay a late wire event against the old service, not just a saved
        // Rust closure. Only the new destination may interpret the ID as Quit.
        let click = (id, "clicked", OwnedValue::from(0_u8), 0_u32);
        assert!(old.call::<_, _, ()>("Event", &click).await.is_err());
        assert!(events.is_empty());
        let current = Proxy::new(&conn, name.as_str(), "/MenuBar", "com.canonical.dbusmenu")
            .await
            .unwrap();
        current.call::<_, _, ()>("Event", &click).await.unwrap();
        assert!(matches!(
            events.try_recv().unwrap().current(),
            Some(Kind::Quit)
        ));
        let sni = item(&conn, &name).await;
        sni.call::<_, _, ()>("Activate", &(0_i32, 0_i32))
            .await
            .unwrap();
        let queued = events.try_recv().unwrap();
        assert!(matches!(queued.clone().current(), Some(Kind::Show)));
        set_host(&conn, &host, false).await;
        wait(&client, TrayStatus::NoHost).await;
        assert!(queued.current().is_none());
        set_host(&conn, &host, true).await;
        wait(&client, TrayStatus::Ready).await;
        registered.try_recv().unwrap();
        conn.release_name(WATCHER).await.unwrap();
        wait(&client, TrayStatus::NoWatcher).await;
        client
            .replace(Tray::new("Latest").menu([MenuItem::show("Show")]))
            .unwrap();
        conn.request_name(WATCHER).await.unwrap();
        wait(&client, TrayStatus::Ready).await;
        let new_name = registered.try_recv().unwrap();
        let sni = item(&conn, &new_name).await;
        assert_eq!(sni.get_property::<String>("Title").await.unwrap(), "Latest");
        client
            .replace(
                Tray::new("Updated")
                    .icon(png(1))
                    .menu([MenuItem::show("Reveal").checked(true)]),
            )
            .unwrap();
        let start = Instant::now();
        while sni.get_property::<String>("Title").await.unwrap() != "Updated" {
            assert!(start.elapsed() < Duration::from_secs(5), "update timed out");
        }
        let icons: Vec<(i32, i32, Vec<u8>)> = sni.get_property("IconPixmap").await.unwrap();
        assert_eq!(icons, [(1, 1, vec![4, 1, 2, 3])]);
        assert!(registered.is_empty());
        Ok(())
    };
    future::or(service.session(), test).await.unwrap();
}

async fn set_host(conn: &Connection, host: &AtomicBool, enabled: bool) {
    host.store(enabled, Ordering::SeqCst);
    let signal = if enabled {
        "StatusNotifierHostRegistered"
    } else {
        "StatusNotifierHostUnregistered"
    };
    conn.emit_signal(None::<&str>, PATH, WATCHER, signal, &())
        .await
        .unwrap();
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

async fn menu_events(menu: &Proxy<'_>, events: &Receiver<Event>) -> i32 {
    let (_, root): (u32, Layout) = menu
        .call("GetLayout", &(0_i32, -1_i32, Vec::<String>::new()))
        .await
        .unwrap();
    let mut branches = root.2.into_iter();
    let more: Layout = branches.next().unwrap().try_into().unwrap();
    let disabled: Layout = branches.next().unwrap().try_into().unwrap();
    let action: Layout = more.2[0].clone().try_into().unwrap();
    let quit: Layout = disabled.2[0].clone().try_into().unwrap();
    assert_eq!(
        String::try_from(action.1["label"].clone()).unwrap(),
        "Act__now"
    );
    assert_eq!(action.1["toggle-state"], OwnedValue::from(1_i32));
    assert_eq!(quit.1["enabled"], OwnedValue::from(false));
    for id in [quit.0, action.0] {
        menu.call::<_, _, ()>("Event", &(id, "clicked", OwnedValue::from(0_u8), 0_u32))
            .await
            .unwrap();
    }
    assert!(matches!(events.try_recv().unwrap().current(), Some(Kind::Action(id)) if id == "act"));
    assert!(events.is_empty());
    action.0
}
