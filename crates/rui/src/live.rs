//! Only live builds call `live`. A snapshot is scoped to one app and one render.
use gpui::App;

pub fn live(file: &'static str, slot: usize, fallback: &'static str) -> String {
    #[cfg(rui_live)]
    if let Some(snapshot) = crate::context::<preview::Snapshot>()
        && let Some(value) = snapshot.0.get(file).and_then(|values| values.get(slot))
    {
        return value.clone();
    }
    let _ = (file, slot);
    fallback.to_owned()
}

pub(crate) fn render<T>(cx: &mut App, body: impl FnOnce(&mut App) -> T) -> T {
    #[cfg(rui_live)]
    if let Some(snapshot) = cx.try_global::<preview::Snapshot>().cloned() {
        return crate::provide(snapshot, || body(cx));
    }
    body(cx)
}

#[cfg(rui_live)]
pub(crate) mod preview {
    use gpui::{App, Global};
    use std::{collections::HashMap, fs, path::PathBuf, rc::Rc, time::Duration};

    type Values = HashMap<String, Vec<String>>;
    #[derive(Clone, Default)]
    pub(super) struct Snapshot(pub Rc<Values>);
    impl Global for Snapshot {}

    pub fn watch(cx: &mut App) {
        if cx.has_global::<Snapshot>() {
            return;
        }
        let Some(path) = std::env::var_os("RUI_LIVE_FILE").map(PathBuf::from) else {
            return;
        };
        cx.set_global(Snapshot::default());
        cx.spawn(async move |cx| {
            let mut previous = Vec::new();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let file = path.clone();
                // Atomic replacements can have the same length and timestamp.
                // Compare the bytes on the background executor, not the UI thread.
                let (bytes, update) = cx
                    .background_executor()
                    .spawn(async move {
                        if let Ok(bytes) = fs::read(file)
                            && bytes != previous
                            && let Ok(values) = serde_json::from_slice::<Values>(&bytes)
                        {
                            return (bytes, Some(values));
                        }
                        (previous, None)
                    })
                    .await;
                previous = bytes;
                if let Some(values) = update {
                    cx.update(|cx| {
                        cx.set_global(Snapshot(Rc::new(values)));
                        cx.refresh_windows();
                    });
                }
            }
        })
        .detach();
    }
}
