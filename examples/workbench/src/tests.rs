use super::Workbench;
use gpui::{
    KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, px, rgb, size,
};
use rui::native::{Root, init};
use rui_kit::Theme;

fn session(test: impl FnOnce(&mut VisualTestContext)) {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Workbench::render, w, cx));
    cx.simulate_resize(size(px(980.), px(676.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    test(cx);
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).unwrap(),
    });
    cx.run_until_parked();
}

fn focus_tabs(cx: &mut VisualTestContext) {
    // Help, appearance, reset, palette, preview switch, then the tab strip.
    for _ in 0..6 {
        press(cx, "tab");
    }
}

fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
}

fn widths(cx: &mut VisualTestContext, color: u32) -> Vec<f32> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        // Rounded corners can split a single surface into multiple draw calls.
        let mut bounds = Vec::new();
        for quad in window.painted_quads() {
            if quad.background == rgb(color).into() && !bounds.contains(&quad.bounds) {
                bounds.push(quad.bounds);
            }
        }
        bounds
            .iter()
            .map(|b| b.size.width.0 / window.scale_factor())
            .collect()
    })
}

#[test]
fn changing_theme_updates_templates_and_native_controls_on_the_same_frame() {
    session(|cx| {
        let assert_frame = |cx: &mut VisualTestContext, palette: Theme, accent: u32, track: u32| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let scale = window.scale_factor();
                let quads = window.painted_quads();
                let painted = |width: f32, height: f32, color: u32| {
                    quads.iter().any(|q| {
                        q.background == rgb(color).into()
                            && q.bounds.size.width.0 == width * scale
                            && q.bounds.size.height.0 == height * scale
                    })
                };
                assert!(painted(980., 676., palette.canvas), "canvas");
                assert!(painted(40., 40., accent), "template logo");
                assert!(painted(36., 20., track), "native switch");
                assert!(
                    quads.iter().any(|q| q.bounds.size.width.0 == 210. * scale
                        && q.background == rgb(palette.panel).into()),
                    "sidebar"
                );
            });
        };
        let light = Theme::light();
        let dark = Theme::dark();
        assert_frame(cx, light, light.accent, light.switch);
        press(cx, "tab");
        press(cx, "tab");
        press(cx, "space");
        assert_frame(cx, dark, dark.accent, dark.accent);
        press(cx, "tab");
        press(cx, "tab");
        press(cx, "down");
        assert_frame(cx, dark, 0x5fe0bb, 0x5fe0bb);
    });
}

#[test]
fn help_and_both_task_menus_drive_the_declarative_owner() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        let has = |cx: &mut VisualTestContext, role: &str, label: &str| {
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                let tree: serde_json::Value =
                    serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
                tree["nodes"].as_object().unwrap().values().any(|node| {
                    let aria = &node["aria"];
                    aria["role"] == role && (label.is_empty() || aria["label"] == label)
                })
            })
        };
        press(cx, "tab");
        press(cx, "enter");
        assert!(has(cx, "Dialog", ""));
        press(cx, "escape");
        assert!(!has(cx, "Dialog", ""));
        for key in [
            "tab",
            "tab",
            "tab",
            "tab",
            "tab",
            "right",
            "enter",
            "tab",
            "shift-f10",
        ] {
            press(cx, key);
        }
        assert!(has(cx, "Menu", "进度操作"));
        press(cx, "down");
        press(cx, "enter");
        assert!(has(cx, "Alert", "任务进度 · 100%"));
        // The increment button is now disabled, so Tab skips it.
        for key in ["tab", "tab", "space"] {
            press(cx, key);
        }
        assert!(has(cx, "Menu", "任务操作"));
        press(cx, "enter");
        assert!(has(cx, "Alert", "任务进度 · 0%"));
        click(cx, 944., 639.);
        assert!(!has(cx, "Alert", ""));
    });
}

#[test]
fn pagination_and_loading_keep_the_current_page_and_skip_inert_targets() {
    use super::History;
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(History::render, History::Props { disabled: false }, w, cx)
    });
    cx.simulate_resize(size(px(540.), px(300.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let has = |cx: &mut VisualTestContext, role: &str, label: &str| {
        cx.update(|w, _| {
            let tree: serde_json::Value =
                serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
            tree["nodes"].as_object().unwrap().values().any(|node| {
                let aria = &node["aria"];
                if aria["role"] != role || aria["label"] != label {
                    return false;
                }
                if role == "ProgressIndicator" {
                    assert!(
                        aria["numeric_value"].is_null() && aria["value"].is_null(),
                        "{aria}"
                    );
                }
                true
            })
        })
    };
    assert!(has(cx, "Label", "第 1 页"));
    // Breadcrumb destination, switch, current page, then page 2.
    for key in ["tab", "tab", "tab", "tab", "enter"] {
        press(cx, key);
    }
    assert!(has(cx, "Label", "第 2 页"));
    for key in ["shift-tab", "shift-tab", "shift-tab", "space"] {
        press(cx, key);
    }
    assert!(has(cx, "ProgressIndicator", "正在加载任务记录"));
    cx.update(|w, _| {
        assert!(
            w.painted_quads()
                .iter()
                .any(|q| q.bounds.size.width.0 == 180. * w.scale_factor()
                    && q.background == rgb(Theme::light().edge).into())
        )
    });
    press(cx, "tab");
    press(cx, "space");
    assert!(!has(cx, "ProgressIndicator", "正在加载任务记录"));
    assert!(has(cx, "Label", "第 2 页"));
    press(cx, "shift-tab");
    press(cx, "enter");
    assert!(has(cx, "Label", "第 1 页"));
}

#[test]
fn browse_resize_and_preview_a_file_without_the_mouse() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        let has = |cx: &mut VisualTestContext, value: &str| {
            cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains(value))
        };
        focus_tabs(cx);
        for key in [
            "right", "right", "right", "right", "enter", "tab", "tab", "right", "right",
        ] {
            press(cx, key);
        }
        assert!(has(cx, "源代码"));
        assert!(has(cx, "180 px"));
        press(cx, "tab");
        press(cx, "right");
        assert!(has(cx, "188 px"));
        for key in [
            "tab",
            "down",
            "tab",
            "tab",
            "right",
            "tab",
            "tab",
            "shift-f10",
        ] {
            press(cx, key);
        }
        assert!(has(cx, "只看所在目录"));
        let menu = cx.update(|w, cx| w.focused(cx).unwrap());
        press(cx, "enter");
        assert!(has(cx, "main.rs") && has(cx, "关闭预览"));
        press(cx, "escape");
        assert!(!has(cx, "关闭预览"));
        assert_ne!(cx.update(|w, cx| w.focused(cx).unwrap()), menu);
        press(cx, "shift-f10");
        assert!(has(cx, "只看所在目录"));
    });
}

#[test]
fn tabs_show_progress_and_independent_nested_palettes() {
    session(|cx| {
        focus_tabs(cx);
        for key in ["right", "enter"] {
            press(cx, key);
        }
        let light = Theme::light();
        assert!(
            widths(cx, light.accent)
                .iter()
                .any(|w| *w > 235. && *w < 280.)
        );
        press(cx, "right");
        press(cx, "enter");
        assert!(!widths(cx, Theme::dark().panel).is_empty());
        assert!(!widths(cx, Theme::dark().accent).is_empty());
        assert!(!widths(cx, light.accent).is_empty());
        assert!(
            widths(cx, Theme::dark().canvas).is_empty()
                || widths(cx, Theme::dark().canvas).iter().all(|w| *w < 500.)
        );
        press(cx, "tab");
        press(cx, "space");
        for t in [light, Theme::dark()] {
            assert!(widths(cx, t.accent).iter().any(|w| *w > 355. && *w < 415.));
        }
    });
}

#[test]
fn comparison_applies_all_sizes_to_each_palette_without_resizing_other_actions() {
    session(|cx| {
        focus_tabs(cx);
        for key in ["right", "right", "enter"] {
            press(cx, key);
        }
        for (field, button) in [(32., 32.), (36., 32.), (20., 20.), (24., 24.), (32., 32.)] {
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                let scale = w.scale_factor();
                let quads = w.painted_quads();
                for t in [Theme::light(), Theme::dark()] {
                    let has = |color, height, min_width| {
                        quads.iter().any(|q| {
                            q.background == rgb(color).into()
                                && q.bounds.size.height.0 == scale * height
                                && q.bounds.size.width.0 > scale * min_width
                        })
                    };
                    assert!(
                        has(t.surface, field, 400.),
                        "field {field} on #{:x}",
                        t.panel
                    );
                    assert!(
                        has(t.danger_surface, button, 24.),
                        "button {button} on #{:x}",
                        t.panel
                    );
                    assert!(has(t.accent, 32., 50.), "unrelated primary action");
                }
            });
            click(cx, 124., 519.);
        }
    });
}

#[test]
fn comparison_synchronizes_edits_errors_and_action_guards_on_both_palettes() {
    session(|cx| {
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        focus_tabs(cx);
        for key in ["right", "right", "enter"] {
            press(cx, key);
        }
        let check = |cx: &mut VisualTestContext, focus: bool, edit: bool, invalid: bool| {
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                let tree: serde_json::Value =
                    serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
                let nodes = tree["nodes"].as_object().unwrap();
                for (mode, t) in [("浅色", Theme::light()), ("深色", Theme::dark())] {
                    let suffix = if invalid {
                        ": 请输入项目名称"
                    } else {
                        ""
                    };
                    let name = format!("{mode} · 项目名称{suffix}");
                    let field = nodes
                        .values()
                        .map(|n| &n["aria"])
                        .find(|a| a["role"] == "TextInput" && a["label"] == name)
                        .unwrap_or_else(|| panic!("missing {name}"));
                    for (action, enabled) in [("Focus", focus), ("SetValue", edit)] {
                        assert_eq!(
                            field["on_action"]
                                .as_array()
                                .is_some_and(|a| a.iter().any(|v| v == action)),
                            enabled,
                            "{field}"
                        );
                    }
                    let border = if !focus {
                        t.outline
                    } else if invalid {
                        t.danger
                    } else {
                        t.input_border
                    };
                    assert!(
                        w.painted_quads().iter().any(|q| {
                            q.bounds.size.width.0 > 400. * w.scale_factor()
                                && q.border_color == rgb(border).into()
                        }),
                        "expected {mode} border #{border:06x}"
                    );
                }
            });
        };
        for (y, focus, edit) in [
            (450., true, true),
            (418., true, false),
            (386., false, false),
        ] {
            click(cx, 60., y);
            click(cx, 890., 270.);
            check(cx, focus, edit, false);
            click(cx, 60., y);
        }
        click(cx, 890., 446.);
        check(cx, true, true, true);
        click(cx, 60., 386.);
        check(cx, false, false, true);
        click(cx, 60., 386.);
        click(cx, 415., 270.);
        cx.simulate_input("Rui");
        cx.run_until_parked();
        click(cx, 60., 482.);
        check(cx, true, true, false);
        click(cx, 890., 270.);
        check(cx, true, true, true);
    });
}

#[test]
fn comparison_follows_selected_accent_in_both_modes_even_at_full_progress() {
    session(|cx| {
        focus_tabs(cx);
        for key in ["right", "right", "enter"] {
            press(cx, key);
        }
        let assert_panels = |cx: &mut VisualTestContext, light: u32, dark: u32, full: bool| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let scale = window.scale_factor();
                let quads = window.painted_quads();
                for (panel, color) in [(Theme::light().panel, light), (Theme::dark().panel, dark)] {
                    let bounds = quads
                        .iter()
                        .find(|q| {
                            q.background == rgb(panel).into()
                                && q.bounds.size.width.0 > 500. * scale
                                && q.bounds.size.height.0 > 100. * scale
                        })
                        .expect("comparison panel")
                        .bounds;
                    let has = |height: f32, min_width: f32| {
                        quads.iter().any(|q| {
                            q.background == rgb(color).into()
                                && bounds.contains(&q.bounds.origin)
                                && q.bounds.size.height.0 == height * scale
                                && q.bounds.size.width.0 >= min_width * scale
                        })
                    };
                    assert!(
                        has(8., if full { 660. } else { 260. }),
                        "progress #{color:06x}"
                    );
                    assert!(has(20., 36.), "switch #{color:06x}");
                    assert_eq!(has(32., 50.), !full, "primary button #{color:06x}");
                }
            });
        };
        click(cx, 78., 225.);
        assert_panels(cx, 0x1463c5, 0x8ccaff, false);
        for _ in 0..3 {
            click(cx, 310., 225.);
        }
        assert_panels(cx, 0x1463c5, 0x8ccaff, true);
        click(cx, 78., 193.);
        assert_panels(cx, 0x087762, 0x5fe0bb, true);
        click(cx, 875., 48.);
        assert_panels(cx, 0x087762, 0x5fe0bb, true);
        click(cx, 78., 161.);
        assert_panels(cx, Theme::light().accent, Theme::dark().accent, true);
    });
}

#[test]
fn form_validation_blocks_the_action_until_edited() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        let assert_form = |cx: &mut VisualTestContext, value: &str, apply: bool, clear: bool| {
            let tree: serde_json::Value = cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                serde_json::from_str(&window.debug_a11y_tree_json().unwrap()).unwrap()
            });
            let control = |role: &str, label: &str| {
                tree["nodes"]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|n| &n["aria"])
                    .find(|a| a["role"] == role && a["label"] == label)
                    .unwrap_or_else(|| panic!("missing {role} {label}"))
            };
            let name = match value.chars().count() {
                0 => "项目名称: 请输入项目名称",
                1..=24 => "项目名称",
                _ => "项目名称: 项目名称不能超过 24 个字符",
            };
            assert_eq!(control("TextInput", name)["value"], value);
            for (label, enabled) in [("应用设置", apply), ("清空名称", clear)] {
                let actions = control("Button", label)["on_action"].as_array().unwrap();
                assert_eq!(
                    actions.iter().any(|a| a == "Click"),
                    enabled,
                    "{label}: {value}"
                );
            }
        };
        assert_form(cx, "Rui Desktop", true, true);
        click(cx, 365., 352.);
        assert_form(cx, "", false, false);
        click(cx, 300., 241.);
        cx.simulate_input("项目");
        cx.run_until_parked();
        assert_form(cx, "项目", true, true);
        cx.simulate_input("12345678901234567890123");
        cx.run_until_parked();
        assert_form(cx, "项目12345678901234567890123", false, true);
    });
}

#[test]
fn grid_edits_are_controlled_and_disabling_discards_the_open_draft() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        focus_tabs(cx);
        for _ in 0..6 {
            press(cx, "right");
        }
        for key in ["enter", "tab", "down", "shift-down", "right", "enter"] {
            press(cx, key);
        }
        let tree = |cx: &mut VisualTestContext| cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        let check_selection = |grid: &str| {
            let json: serde_json::Value = serde_json::from_str(grid).unwrap();
            let selected = json["nodes"]
                .as_object()
                .unwrap()
                .values()
                .map(|n| &n["aria"])
                .filter(|a| a["role"] == "Row" && a["selected"] == true)
                .map(|a| a["row_index"].as_u64().unwrap())
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(selected, [2, 3].into());
        };
        let grid = tree(cx);
        check_selection(&grid);
        assert!(grid.contains("T-00002 · 团队"));
        cx.simulate_input("交付组");
        press(cx, "enter");
        assert!(tree(cx).contains("交付组"));
        press(cx, "enter");
        cx.simulate_input("未提交");
        click(cx, 60., 386.);
        let disabled = tree(cx);
        check_selection(&disabled);
        assert!(disabled.contains("交付组") && !disabled.contains("未提交"));
        assert!(!disabled.contains("TextInput"));
        // The switch, not the cancelled editor, should still own focus.
        for key in ["space", "tab", "tab", "enter"] {
            press(cx, key);
        }
        let reopened = tree(cx);
        assert!(reopened.contains("T-00002 · 团队") && reopened.contains("交付组"));
    });
}

#[test]
fn records_disable_blocks_sort_selection_and_popup_until_restored() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        focus_tabs(cx);
        for key in ["right", "right", "right", "enter", "shift-tab", "space"] {
            press(cx, key);
        }
        let tree = |cx: &mut VisualTestContext| cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        click(cx, 380., 152.);
        assert!(!tree(cx).contains("ListBoxOption"));
        click(cx, 315., 197.);
        click(cx, 315., 263.);
        let disabled = tree(cx);
        assert!(disabled.contains("记录列表") && disabled.contains("记录编号 ↑"));
        assert!(disabled.contains("备注 · R-00001"));
        click(cx, 60., 386.);
        click(cx, 315., 263.);
        assert!(tree(cx).contains("备注 · R-00002"));
        click(cx, 315., 197.);
        assert!(tree(cx).contains("记录编号 ↓"));
        click(cx, 380., 152.);
        assert!(tree(cx).contains("ListBoxOption"));
    });
}

#[test]
fn table_sort_reorders_records_without_changing_the_selected_id() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        let assert_table = |cx: &mut VisualTestContext, header: &str, id: &str| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let tree = window.debug_a11y_tree_json().unwrap();
                assert!(tree.contains(header), "missing {header}");
                assert!(tree.contains(&format!("备注 · {id}")), "missing {id}");
            });
        };
        focus_tabs(cx);
        for key in [
            "right", "right", "right", "enter", "tab", "tab", "tab", "tab",
        ] {
            press(cx, key);
        }
        assert_table(cx, "记录编号 ↑", "R-00001");
        press(cx, "enter");
        assert_table(cx, "记录编号 ↓", "R-00001");
        press(cx, "home");
        assert_table(cx, "记录编号 ↓", "R-10000");
        press(cx, "tab");
        press(cx, "space");
        assert_table(cx, "来源 ↑", "R-10000");
        press(cx, "home");
        press(cx, "down");
        assert_table(cx, "来源 ↑", "R-00004"); // second engineering record
    });
}

#[test]
fn table_selection_and_notes_survive_modal_round_trips() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        let controls = |cx: &mut VisualTestContext| -> Vec<(String, String)> {
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                let tree: serde_json::Value =
                    serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
                tree["nodes"]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|n| &n["aria"])
                    .filter_map(|a| {
                        Some((
                            a["label"].as_str()?.to_owned(),
                            a["value"].as_str().unwrap_or_default().to_owned(),
                        ))
                    })
                    .collect()
            })
        };
        let has = |cx: &mut VisualTestContext, label: &str, value: &str| {
            let controls = controls(cx);
            assert!(
                controls.contains(&(label.into(), value.into())),
                "{label} / {value}: {controls:?}"
            );
        };
        focus_tabs(cx);
        for key in ["right", "right", "right", "enter"] {
            press(cx, key);
        }
        has(cx, "备注 · R-00001", "");
        for key in ["tab", "tab", "tab", "end"] {
            press(cx, key);
        }
        has(cx, "备注 · R-10000", "");
        press(cx, "shift-tab");
        press(cx, "space");
        has(cx, "备注内容", "");
        press(cx, "tab");
        cx.simulate_input("第一行");
        press(cx, "enter");
        cx.simulate_input("第二行");
        cx.run_until_parked();
        has(cx, "备注内容", "第一行\n第二行");
        press(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-enter"
            },
        );
        assert!(!controls(cx).iter().any(|(name, _)| name == "备注内容"));
        press(cx, "space");
        has(cx, "备注内容", "第一行\n第二行");
        press(cx, "escape");
        for key in ["shift-tab", "space", "down", "enter"] {
            press(cx, key);
        }
        has(cx, "备注 · R-00001", "");
        for key in ["tab", "tab", "end"] {
            press(cx, key);
        }
        has(cx, "备注 · R-00100", "");
    });
}

#[test]
fn schedule_readonly_keeps_the_date_editable_and_both_text_values_selectable() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        focus_tabs(cx);
        for key in [
            "right",
            "right",
            "right",
            "right",
            "right",
            "enter",
            "shift-tab",
            "space",
            "tab",
            "tab",
        ] {
            press(cx, key);
        }
        let check = |cx: &mut VisualTestContext, label: &str, value: &str| {
            let tree: serde_json::Value =
                cx.update(|w, _| serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap());
            let focus = &tree["nodes"][tree["gpui_focus"].as_str().unwrap()]["aria"];
            assert_eq!(focus["label"], label, "{focus}");
            assert_eq!(focus["value"], value);
            assert!(
                !focus["on_action"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a == "SetValue")
            );
        };
        check(cx, "负责团队", "设计组");
        press(cx, "down");
        assert!(!cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("ListBoxOption")));
        for key in ["tab", "enter", "right", "enter", "tab", "up"] {
            press(cx, key);
        }
        check(cx, "预计工时", "4");
        assert!(cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("2028-02-29")));
    });
}

#[test]
fn scheduling_filters_teams_commits_leap_day_and_syncs_both_hour_inputs() {
    session(|cx| {
        cx.simulate_accessibility_activation();
        focus_tabs(cx);
        let tree = |cx: &mut VisualTestContext| cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        for key in ["right", "right", "right", "right", "right", "enter", "tab"] {
            press(cx, key);
        }
        cx.simulate_input("桌面");
        cx.run_until_parked();
        assert!(tree(cx).contains("ListBoxOption"));
        press(cx, "enter");
        assert!(tree(cx).contains("桌面开发组"));
        for key in ["tab", "enter", "right", "enter"] {
            press(cx, key);
        }
        assert!(tree(cx).contains("2028-02-29"));
        press(cx, "tab");
        press(cx, "right");
        assert!(tree(cx).contains("\"value\": \"4.5\""));
        press(cx, "tab");
        press(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
        );
        cx.simulate_input("6.7");
        press(cx, "enter");
        assert!(tree(cx).contains("\"numeric_value\": 6.5"));
        press(cx, "up");
        assert!(tree(cx).contains("\"numeric_value\": 7.0"));
        for label in ["工时滑块", "开始日期", "负责团队", "排期"] {
            press(cx, "shift-tab");
            let t: serde_json::Value = serde_json::from_str(&tree(cx)).unwrap();
            let focus = &t["nodes"][t["gpui_focus"].as_str().unwrap()]["aria"];
            assert_eq!(focus["label"], label, "{focus}");
        }
    });
}
