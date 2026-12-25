//! An ordinary template consumer. Keep Rui Kit out of this dependency graph.
rui::components!();
pub mod cache;

#[cfg(test)]
mod click;

#[cfg(test)]
mod tests {
    use super::Scene;
    use gpui::TestAppContext;
    use rui::native::Root;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn media_keys_resolve_from_the_package_without_kit() {
        use gpui::AssetSource;
        let assets = rui::assets!().unwrap();
        let png = assets.load(&rui::asset!("bands.png")).unwrap().unwrap();
        assert_eq!(png.as_ref(), include_bytes!("assets/bands.png"));
        assert!(
            assets
                .load("square.svg")
                .unwrap()
                .unwrap()
                .starts_with(b"<svg")
        );
        assert!(assets.load("../bands.png").unwrap().is_none());
    }

    #[test]
    fn each_scene_rebuilds_once_per_notification() {
        let mut app = TestAppContext::single();
        app.update(rui::native::init);
        for case in 0..3 {
            let renders = Rc::new(Cell::new(0));
            let props = Scene::Props {
                case,
                renders: renders.clone(),
            };
            let (root, cx) =
                app.add_window_view(|w, cx| Root::mount_with(Scene::render, props, w, cx));
            cx.run_until_parked();
            let initial = renders.get();
            assert!(initial > 0);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            assert_eq!(renders.get(), initial + 1);
            cx.update(|w, _| w.remove_window());
        }
    }
}

#[cfg(test)]
mod authoring;
