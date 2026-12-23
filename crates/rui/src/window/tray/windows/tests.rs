//! No real shell calls, visible windows, menu tracking, or input injection.
use super::*;
use crate::window::Menu;
use image::{ImageFormat, Rgba, RgbaImage};

#[test]
fn registration_negotiates_v4_after_each_add_and_cleans_up_on_failure() {
    for (restart, fail, expected, ok) in [
        (false, None, vec![NIM_ADD, NIM_SETVERSION], true),
        (false, Some(NIM_ADD), vec![NIM_ADD], false),
        (true, None, vec![NIM_ADD, NIM_SETVERSION], true),
        (
            true,
            Some(NIM_ADD),
            vec![NIM_ADD, NIM_MODIFY, NIM_SETVERSION],
            true,
        ),
        (
            true,
            Some(NIM_SETVERSION),
            vec![NIM_ADD, NIM_SETVERSION, NIM_DELETE],
            false,
        ),
    ] {
        let mut calls = Vec::new();
        let result = register(
            |op| {
                calls.push(op);
                Some(op) != fail
            },
            restart,
        );
        assert_eq!(result.is_ok(), ok);
        assert_eq!(calls, expected);
    }
    assert!(register(|_| false, true).is_err());
}

#[test]
fn a_late_update_cannot_revive_a_cancelled_tray() {
    let generation = AtomicUsize::new(1);
    assert!(advance(&generation, 1));
    assert!(!advance(&generation, 1));
    generation.store(0, Ordering::Release);
    assert!(!advance(&generation, 2));
    assert!(!advance(&generation, 0));
    assert_eq!(generation.load(Ordering::Acquire), 0);
}

#[test]
fn selection_checks_v4_id_and_preserves_signed_monitor_coordinates() {
    let event = |code| ((ICON_ID << 16) | code) as isize;
    for code in [NIN_SELECT, NIN_KEYSELECT, WM_CONTEXTMENU] {
        assert!(selection(event(code)));
        assert!(!selection(code as isize));
    }
    assert!(!selection(event(WM_LBUTTONUP)));
    let point = anchor(((-300isize) << 16) | 0xfffe);
    assert_eq!((point.x, point.y), (-2, -300));
}

#[test]
fn tooltip_reserves_nul_and_never_splits_a_surrogate_pair() {
    let text = "a".repeat(126) + "\u{20000}";
    assert_eq!(resources::tooltip(&text)[126..], [0, 0]);
    let tip = resources::tooltip(&text[1..]);
    assert_eq!(String::from_utf16(&tip[..127]).unwrap(), text[1..]);
    assert_eq!(tip[127], 0);
}

fn png(height: u32) -> Vec<u8> {
    let mut data = io::Cursor::new(Vec::new());
    let mut image = RgbaImage::from_pixel(32, height, Rgba([1, 2, 3, 255]));
    image.put_pixel(0, 0, Rgba([1, 2, 3, 0]));
    image.write_to(&mut data, ImageFormat::Png).unwrap();
    data.into_inner()
}

#[test]
fn png_is_square_bgra_with_a_packed_transparency_mask() {
    assert!(resources::pixels(&png(16)).is_err());
    let (mask, bgra) = resources::pixels(&png(32)).unwrap();
    assert_eq!(mask[0], 0x80);
    assert_eq!(bgra[..8], [0, 0, 0, 0, 3, 2, 1, 255]);
}

#[test]
fn rejected_update_keeps_the_old_callback_and_valid_update_invalidates_it() {
    // SAFETY: null selects our module. Build only local icon/menu resources;
    // HWND is null and all shell operations are replaced with test closures.
    let module = unsafe { GetModuleHandleW(null()) };
    let mut entry = Entry::new(null_mut(), module, Tray::new("old"), FIRST_CALLBACK).unwrap();
    let bad = Tray::new("").icon(b"bad PNG");
    assert!(
        entry
            .replace(module, bad, |_| panic!("invalid icon reached shell"))
            .is_err()
    );
    let new = Tray::new("").icon(png(32));
    let mut callbacks = Vec::new();
    let failed = entry.replace(module, new.clone(), |candidate| {
        callbacks.push(candidate.callback());
        candidate.callback() == FIRST_CALLBACK
    });
    assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::Other);
    assert_eq!(callbacks, [FIRST_CALLBACK + 1, FIRST_CALLBACK]);
    let lost = entry.replace(module, new.clone(), |_| false);
    assert_eq!(lost.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert_eq!(entry.callback(), FIRST_CALLBACK);
    entry.replace(module, new, |_| true).unwrap();
    assert_ne!(entry.callback(), FIRST_CALLBACK);
}

#[test]
fn nested_native_menu_respects_ancestor_disabling_and_checked_state() {
    let submenu = |title| {
        MenuItem::submenu(Menu::new(title).items([
            MenuItem::show("Show").checked(true),
            MenuItem::separator(),
            MenuItem::quit("Quit").disabled(true),
        ]))
    };
    let mut actions = Vec::new();
    let menu = resources::Menu::build(
        vec![submenu("A & B"), submenu("Off").disabled(true)],
        &mut actions,
        false,
    )
    .unwrap();
    assert!(matches!(actions.as_slice(), [Kind::Show]));
    // SAFETY: read-only inspection of unattached menu handles while owned.
    unsafe {
        let active = GetSubMenu(menu.0, 0);
        let inactive = GetSubMenu(menu.0, 1);
        assert!(!active.is_null() && !inactive.is_null());
        let state = |menu, index| {
            let flags = GetMenuState(menu, index, MF_BYPOSITION);
            assert_ne!(flags, u32::MAX);
            flags
        };
        assert_ne!(state(active, 0) & MF_CHECKED, 0);
        assert_ne!(state(active, 1) & MF_SEPARATOR, 0);
        assert_ne!(state(active, 2) & MF_GRAYED, 0);
        assert_ne!(state(inactive, 0) & MF_GRAYED, 0);
    }
}

#[test]
fn restore_only_unminimizes_the_target_and_preserves_maximization() {
    assert_eq!(visibility::restore(SW_SHOWMINIMIZED, true), SW_RESTORE);
    assert_eq!(
        visibility::restore(SW_SHOWMINIMIZED, false),
        SW_SHOWMINNOACTIVE
    );
    assert_eq!(visibility::restore(SW_SHOWMAXIMIZED, true), SW_SHOWNA);
    assert_eq!(visibility::restore(SW_SHOWNORMAL, false), SW_SHOWNA);
}
