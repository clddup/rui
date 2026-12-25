use crate::Theme;
use rui::Appearance;
pub(crate) fn option() -> Appearance {
    let t = Theme::current();
    Appearance {
        hover_fill: Some(t.subtle_hover),
        ..Default::default()
    }
}
pub(crate) fn selected() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.subtle),
        ..Default::default()
    }
}
