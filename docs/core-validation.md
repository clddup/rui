# Rui 组件作者验收记录

目标：按[冻结的 24 项能力和 39 个组件](core-capabilities.md)逐项实施。以编译后公开渲染入口和行为为准，不按新增文件数统计。这里的用例名是最小回归入口，允许一个组合用例同时约束多个组件；完整预期和正反边界见原清单同名行。实际通过与否由工作区测试输出判定，不能只看静态清单。

### 本地执行结果（2026-12-25，macOS arm64，基线 7a5834e + 工作树）

- 20 个 Rust 入口迁移，16 个原模板复核，合计 36 个公开入口由模板生成。另有 3 个原生入口。源码归档包含全部 44 份 Kit 模板，辅助模板及兼容转发不计入 36。
- 复审后工作区 568 通过、0 失败（比复审前多 16 个测试）、14 个 opt-in 测量默认忽略。下表 63 行映射到 71 个不同的通过用例；没有使用忽略的用例填表。过滤、排序、滚动、宽表、变高表与窗口关停另跑 Release，见下文。
- 源码目录、编译后 rustdoc 入口和用例日志三方核对通过。Python 测试 33 通过；工作区严格 Clippy（含 binding-probe、profile-updates 和 embedded-source）、Rust 和模板格式检查通过。
- 仓外 CLI 与独立组件库均已重新构建，中文路径迁移、锁文件、诊断、打包和 Live 通过。复审后的日志在本地 `dist/review/`（`workspace.log`、`python.log`、`clippy.log`、`sdk.log` 和 `bench.log`）。复审前的日志在 `dist/full-kit/` 下的 `acceptance.log`、`clippy.log`、`sdk-final.log`、`window.log`、`check-*.log` 和 `profiles-*.log`。分发后按下文复跑，不依赖这些本地文件。
- 三路独立代码复审与交叉检查覆盖交互和状态、组件及虚拟视口、验收与分发。审查由独立 AI 代理执行，修复另经主线程验证；不代表外部人员签字或发布认证。

## 核心能力

| 编号 | 验证场景 | 工作区测试 |
| --- | --- | --- |
| A1 | 仓外库增加组件，消费者无需改编译器；缺字段定位到调用处 | `third_party_template_mounts_consumer_parts_and_routes_multi_selection` |
| A2 | 重排保留状态，换模板重置，重复键报告错误；跨库同名模板不串状态 | `authoring::parts_follow_the_row_key_and_replacing_the_template_resets_its_mounts` |
| A3 | 父级拒绝、延迟接受、外部覆盖；一次意图最多派发一次，不制造中转 State | `kit::controlled_updates_can_be_accepted_or_rejected_by_the_parent` |
| A4 | 嵌套主题、同帧共享快照、只换回调、窗口隐藏后恢复；旧快照可释放 | `store::tests::one_snapshot_per_frame_even_when_a_worker_publishes_during_render`、`runtime::lazy::lazy_parts_share_the_root_snapshot_until_the_draw_ends` |
| A5 | 未显示的插槽不启动绘制副作用；快速离开、换键、卸载、关窗后不触发旧回调，资源只释放一次 | `task::tests::replacement_and_unmount_drop_pending_work_without_completing`、`authoring::discarded_region_cancels_capture_and_routing_preserves_focus`、`authoring::discarded_layer_cannot_focus_and_rejected_tab_does_not_escape` |
| B1 | 深浅主题局部覆盖；禁用、只读、加载、悬停、按下、键盘焦点组合；状态变化不改变命中区 | `interaction::button_states_paint_without_moving_or_reactivating_disabled_controls` |
| B2 | Label 截断但保留全文；FormField 错误提示换行，空白不生成多余节点、不占 Tab | `kit::form_feedback_tracks_validation_without_stealing_editor_focus` |
| B3 | 嵌套滚动与 1/1.25/1.5/2 倍缩放，尺寸不变零重复通知；重订阅有初值，无布局循环 | `authoring::focus_request_and_horizontal_clip_follow_scale_and_disable` |
| B4 | 开关中途反向不跳跃；加载停止、隐藏或卸载后不持续请求帧；退场不抢焦点 | `motion::finished_and_cancelled_motion_stop_requesting_frames` |
| B5 | 同资源重复使用、切换来源、缩放、装饰图标不重复朗读，未引用图标不进应用 | `kit::named_icons_use_only_explicit_accessible_names` |
| C1 | 按下后移出、重挂、换绑、遮挡、禁用、失焦、换屏；内层消费后外层不误触 | `click::press_follows_the_mounted_key_and_uses_the_current_callback`、`select_trigger_rejects_mixed_releases_and_cross_scale_clicks`、`grid_ignores_unpaired_mouse_releases_in_header_and_body` |
| C2 | 拖出边界仍能结束；Esc、失焦、换屏、卸载取消；相邻分隔条不串事件，拖动不触发点击 | `authoring::authoring_routing_capture_scroll_and_release_are_mount_bound`、`authoring::discarded_region_cancels_capture_and_routing_preserves_focus` |
| C3 | 正反 Tab、重排、删除活动项、禁用、嵌套弹窗、关闭非顶层；恢复目标消失时回到有效父组 | `dialog_traps_focus_and_restores_only_after_parent_accepts`、`primitives::modal::tests::programmatic_focus_cannot_escape_the_topmost_dialog`、`primitives::modal::tests::handle_requests_must_originate_in_the_target_window`、`primitives::focus::focus_group_skips_discarded_slots_in_both_directions_and_at_the_edges` |
| C4 | 单选组移动即选择，Tabs 只移焦点；空格激活一次；嵌套 Esc 每次只关闭一层 | `kit::radio_selection_follows_focus_but_tabs_require_activation`、`authoring::nested_layers_dismiss_only_the_innermost_owner` |
| C5 | 中文组词中 Enter/Esc 不误提交或清空；粘贴、只读、外部改值、换绑、焦点恢复和候选位置 | `authoring::template_editor_handle_focus_and_inspection_do_not_retain_disabled_targets` |
| C6 | 读树与外观一致；鼠标、键盘、辅助动作走同一请求；禁用拒绝全部入口；实际读屏与测试树证据分开 | `disabled_mixed_checkbox_remains_visible_and_inert`、`branch_disclosure_is_named_and_actionable_without_an_extra_tab_stop` |
| C7 | 重排、重复键、空数据、全禁用、最后一步不足步长、非有限输入、父级拒绝 | `authoring::selection_requests_are_keyed_and_never_mutate_the_source` |
| D1 | 四角触发，滚动、缩放和窗口变小时跟随；锚点卸载安全关闭；纯提示不遮断触发器 | `open_popover_tracks_fractional_scale_and_resize_without_refocusing` |
| D2 | Dialog 内打开菜单，按 Esc 只关菜单；拒绝关闭不归焦；遮罩点击不穿透；Toast 不抢输入 | `commands::menu_inside_dialog_owns_first_escape`、`authoring::accepted_layer_tab_uses_direction_even_after_unrelated_redraws`、`controlled_layer_cannot_override_modal_or_another_windows_context` |
| D3 | 键盘移动使高亮项可见；嵌套滚动到边缘可交接，数据更新维持锚点，失效句柄无操作 | `authoring::authoring_routing_capture_scroll_and_release_are_mount_bound`、`primitives::scroll::tests::nested_scroll_hands_off_only_at_the_edge_and_releases_discarded_slots`、`primitives::scroll::prepending_a_key_preserves_the_partial_offset_on_both_axes` |
| D4 | Tree 只投影可见分支，滚动不全量挂载；重排和折叠后按键恢复焦点，禁用保留展开状态 | `public_virtual_parts_follow_captured_changes_without_remounting_the_source` |
| D5 | Table 保留单选、排序请求、相邻列缩放，横滚表头与行对齐；宽表只构建窗口及缓冲范围，无重复提交 | `typed_fragments_are_lazy_and_track_the_horizontal_band_and_business_key`、`header_activation_does_not_select_or_edit_the_current_row`、`tests::table_sort_reorders_records_without_changing_the_selected_id` |
| E1 | 仓外库无直接 GPUI 依赖；应用消费、补全、错误修复、热更新、中文路径搬迁、锁定构建均可复现 | `components::generated_projects_use_static_kit_interfaces_without_source_locations` |
| E2 | 空闲无自激刷新；重复开关挂载数回落；大列表验证惰性；无操作点击不增加无关业务构建；异常数据保留重测 | `interaction::stable_samples_redraw_status_without_rebuilding_the_grid` |

## Kit 逐项对照

位置相对于 `crates/rui-kit/src`。基础依赖还包括清单规定的组合、状态、生命周期、主题、语义、工具与成本检查。Windows TitleBar 不计入跨平台分母。

| 组件 | 入口 | 专项依赖 | 关键行为与反例 | 工作区测试 |
| --- | --- | --- | --- | --- |
| Button | `actions/Button.rui` | B4 C1 C3 C4 | 加载保宽，键盘与点击等价，去除原生样式接线 | `button_variants_hover_and_dispatch_only_when_enabled` |
| Panel | `layout/Panel.rui` | A1 B1 | 命名插槽、局部主题、无额外焦点 | `kit::panel_slots_empty_action_and_decorations_preserve_geometry_and_focus` |
| Separator | `layout/Separator.rui` | B1 C6 | 横竖尺寸正确且装饰不占辅助树 | `kit::panel_slots_empty_action_and_decorations_preserve_geometry_and_focus` |
| EmptyState | `feedback/EmptyState.rui` | A1 B2 | 可选描述和操作槽，不多读空文字 | `kit::panel_slots_empty_action_and_decorations_preserve_geometry_and_focus` |
| FormField | `forms/FormField.rui` | B2 C6 | 错误优先、提示关联、删除私有原生文本 | `kit::form_feedback_tracks_validation_without_stealing_editor_focus` |
| Label | `feedback/Label.rui` | B2 C6 | 视觉截断，辅助树全文 | `labels_keep_full_values_across_truncation_and_updates_without_extra_tab_stops` |
| Skeleton | `feedback/Skeleton.rui` | B1 B3 | 宽高约束、非法值回退、不抢交互 | `kit::panel_slots_empty_action_and_decorations_preserve_geometry_and_focus` |
| Loading | `feedback/Loading.rui` | B4 C6 | 不确定进度、可读名称、卸载停帧 | `tests::pagination_and_loading_keep_the_current_page_and_skip_inert_targets` |
| Progress | `feedback/Progress.rui` | B1 C6 | 0–100、NaN、比例与语义值一致 | `fill_width_tracks_the_clamped_percentage_including_invalid_values` |
| Checkbox | `forms/Checkbox.rui` | C1 C3 C4 C6 | 半选激活请求真，父级可拒绝，标签可点 | `activation_requests_a_value_without_changing_the_controlled_state` |
| Switch | `forms/Switch.rui` | B4 C1 C4 C6 | 开关角色、快速反向动画与受控状态一致 | `controlled_switch_retargets_in_flight_and_settles_without_motion_when_required` |
| RadioGroup | `forms/RadioGroup.rui` | C3 C4 C7 | 方向键移动即请求选中，跳过禁用 | `kit::radio_selection_follows_focus_but_tabs_require_activation` |
| Tabs | `navigation/Tabs.rui` | C3 C4 C7 | 焦点与选择分离，确认才提交 | `kit::radio_selection_follows_focus_but_tabs_require_activation` |
| Accordion | `layout/Accordion.rui` | A1 C3 C4 | 组名、标题导航，不擅自决定单开或多开 | `controlled_panels_follow_the_owner_and_only_visible_controls_join_tab_order` |
| AccordionItem | `layout/AccordionItem.rui` | C3 C4 C6 | 展开关系正确，折叠后内容不能获焦 | `controlled_panels_follow_the_owner_and_only_visible_controls_join_tab_order` |
| Breadcrumb | `navigation/Breadcrumb.rui` | B2 C1 C6 | 末项为当前页，不可激活，禁用项无请求 | `tests::pagination_and_loading_keep_the_current_page_and_skip_inert_targets` |
| Pagination | `navigation/Pagination.rui` | C3 C4 C7 | 首末边界、当前页、禁用与非法页码 | `zero_single_last_shrunk_and_rejected_pages_are_not_silent_model_edits` |
| TextField | `forms/TextField.rui` | B2 C5 | 组合输入、占位符、只读和禁用 | `text_field_forwards_edited_value_to_root_props`、`kit::editing_modes_and_busy_buttons_update_in_place`、`runtime::input::tests::ime_preserves_utf16_selection_across_scaling_and_resolves_pending_values` |
| TextArea | `forms/TextArea.rui` | C4 C5 D3 | 多行换行与平台提交键区分 | `runtime::input::tests::textarea_normalizes_line_endings_and_restores_declined_edits` |
| SearchField | `forms/SearchField.rui` | C1 C3 C5 | 组词期间不清空；清空后焦点、外部回写 | `preedit_survives_dpi_changes_and_clear_is_a_controlled_request` |
| NumberInput | `forms/NumberInput.rui` | C4 C5 C7 | 非法草稿、失焦、上下步进与小数边界 | `incomplete_drafts_cancel_commit_and_restore_rejected_values`、`incrementing_an_invalid_draft_at_max_restores_without_a_request` |
| Slider | `forms/Slider.rui` | B3 C2 C4 C7 | 无 RangeTrack 依赖，拖动、键盘、辅助动作同值域 | `slider_keys_and_drag_use_the_controlled_value_and_instance` |
| ColorPicker | `forms/ColorPicker.rui` | A3 C7 | 复用改造后的 Slider，拒绝请求不污染其他通道 | `each_request_preserves_other_channels_even_when_parent_rejects_it` |
| SplitPane | `layout/SplitPane.rui` | B3 C2 C4 | 约束收缩再恢复、捕获取消、键盘调节 | `splitters_isolate_drags_and_keep_preferences_across_window_constraints` |
| Tooltip | `overlay/Tooltip.rui` | A5 C1 D1 D2 | 延时可撤销，触发器仍可交互 | `tooltip_respects_delay_cancel_reentry_theme_and_removal` |
| Toast | `feedback/Toast.rui` | C6 D1 D2 | 通知可读、关闭受控、不抢焦点 | `commands::notification_does_not_move_focus_and_waits_for_its_owner` |
| Popover | `overlay/Popover.rui` | C3 D1 D2 | 触发槽、边界翻转、非模态恢复焦点 | `keyboard_and_mouse_popovers_restore_focus_and_fit_the_bottom_corner` |
| Dialog | `overlay/Dialog.rui` | C3 C4 D2 D3 | 嵌套、拒绝关闭、背景不可聚焦 | `nested_dialog_returns_to_last_child_and_ignores_unused_slots` |
| Drawer | `overlay/Drawer.rui` | B3 C3 D2 D3 | 侧边布局由模板决定，与弹窗共享通用焦点策略 | `tests::edit_palette_in_drawer` |
| DropdownMenu | `overlay/DropdownMenu.rui` | C3 C4 C7 D1 D2 | 下拉定位、禁用跳过、确认与关闭顺序 | `commands::dropdown_keeps_command_identity_and_handles_unavailable_items` |
| ContextMenu | `overlay/ContextMenu.rui` | C1 C4 D1 D2 | 右键锚点与键盘唤起，关闭不穿透 | `commands::context_menu_uses_pointer_and_keyboard_anchor_and_dismisses_without_stealing_clicks` |
| Select | `overlay/Select.rui` | C3 C7 D1 D2 D3 | 无 ChoicePopup 依赖，高亮与选择分离，滚动跟随 | `select_skips_disabled_and_keeps_cursor_by_id_when_reordered`、`select_trigger_rejects_mixed_releases_and_cross_scale_clicks` |
| Combobox | `forms/Combobox.rui` | C5 C7 D1 D2 D3 | 预编辑、筛选、空结果、提交、取消与只读 | `selection_follows_ids_and_never_overwrites_the_owners_value` |
| DatePicker | `overlay/DatePicker.rui` | C3 C4 C7 D1 D2 | 日历规则在库，闰日、跨月、日期范围与键盘导航 | `month_and_year_navigation_never_commit_until_confirmed` |
| Tree | `data/Tree.rui` | C4 C6 D3 D4 | 无专属视口；展开投影、缩进、折叠归焦、业务键保持 | `data::tree::tests::retained_rows_follow_selection_theme_and_latest_parent_handler`、`branch_disclosure_is_named_and_actionable_without_an_extra_tab_stop` |
| Table | `data/Table.rui` | C2 C7 D3 D5 | 无专属视口；可排序表头、单选、拖动列界不触发排序 | `resizing_columns_changes_only_the_adjacent_pair_without_sorting`、`tests::table_sort_reorders_records_without_changing_the_selected_id` |
| Icon | `icon.rs` | B5 C6 | 按需内嵌、自有路径与装饰语义，不含业务图标策略 | `kit::named_icons_use_only_explicit_accessible_names` |
| VirtualList | `data/mod.rs` | A2 D3 D4 | 可见范围和缓冲有界，外部行片段可用，不识别 Tree | `data::viewport::tests::fixed_height_scroll_builds_only_the_painted_band` |
| DataGrid | `data/grid.rs` | A2 D3 D5 | 双向裁剪、编辑和单元格协议，不识别 Table | `typed_fragments_are_lazy_and_track_the_horizontal_band_and_business_key`、`grid_ignores_unpaired_mouse_releases_in_header_and_body`、`header_activation_does_not_select_or_edit_the_current_row` |

## 独立复审与修复（2026-12-25）

三路先分别审查，再交叉检查不属于自己实现的路径。实际失败用例纳入上表，不以代码扫描代替交互测试。

- **窗口、输入与资源。** 原来被父级丢弃的插槽仍会抢焦、注册浮层或保留拖动。现在按实际挂载建立 Layer、Region、Dwell、Scroll 的会话。保焦拖动仍能收到 Esc，路由 stop 不吞掉同节点的手势。拒绝关闭不移动焦点，延迟接受时按最近一次 Tab 的方向遍历；嵌套只处理最内层，后台窗口不再持有输入菜单的全局标志。Task 的请求源和句柄目标必须同窗，程序化焦点和分组导航不得穿透模态框。
- **虚拟视口和组件。** 仅在本轮绘制期间持有 Store 快照，发布穿插在两个惰性片段之间时，两者和根保持一致，绘制结束后旧快照可释放。嵌套滚动按边界交接，双轴前插保留部分可见项的位置。表头和行拒绝错键松开与跨禁用周期按压；DataGrid 表头不触发行选择和编辑。普通 Table 保留[原有行导航](data.md)。树展开按钮暴露独立可访问动作，数字输入达到上界时仍可撤销非法草稿。
- **工具和交付。** 验收脚本拦截通过分组别名、原生白名单模块重导出或注册函数指针绕过作者边界，逐条验证同一行的多项证据。源码包显式包含五份复跑脚本及其导入依赖，按白名单分发，不复制整个 CI 目录。
- **复测中发现的回退。** 在根挂载时全局刷新键绑定曾让首次构建从 1 变为 2；改为只安装私有上下文。过度限制表头按键曾使工作台按 Home 无法到达 R-10000；修复后保留原工作台断言。普通 CLI 与嵌入源码的 CLI 会写入同一路径，工作区测试与 SDK 验收须先后执行，避免覆盖运行中的被测程序。

## 边界与复核方法

- 静态检查从公开 `use` 和重导出、模板与 Rust 辅助文件、构建期样式注册、CLI 声明和文档目录校对同一集合。包括别名、集合形式的导入、宏体、间接辅助文件、已知绕过路径；不是通用 Rust 语义分析。变异测试分别引入未知导出、缺失模板、错误角色、旧桥接、私有调用、错误测试记录与原生渲染源。
- 独立的产物检查不从模板文件名推断实现：从 rustdoc 公开目录找到每个实际 `render` 的源码。普通入口必须指向构建产物 `out/rui/<类别>/<组件>.rs`，Icon、VirtualList 和 DataGrid 分别定位到 `icon.rs`、`data/mod.rs`、`data/grid.rs`。显式处理 Icon 模块别名和 Drawer 复用 Dialog 属性。该检查不依赖编译器提供的 Kit 注册名单。
- 再查实现分工：Kit 的注册只提供外观值；`Surface`、`Region`、`Scroll`、`Layer`、`Modal`、`Dwell`、`Floating` 和编辑器不依赖 Kit。Checkbox 的三态到下一值、Slider 的数值换算、Picker 的游标、DatePicker 的日期计算、Tree 的可见分支与 Table 的排序均在库侧。核心中的 Checkbox、Slider 等枚举项仅描述辅助角色。原生视口的缓存、焦点、列宽、命中、可见行及编辑器属于宿主。图标资源、Windows 标题栏不可成为普通组件绕行通道。
- 兼容：旧预览的 TreeViewport、TableViewport 仅转发至 TreeBody 或 DataGrid，0.5 前保留；本次开发中的 RangeTrack、ChoicePopup、EditorAction、ModalHeading 不在发布基线，分别改为 Region 手势、Layer 与模板、Surface 绑定 editor、Modal 标题与 Heading。迁移见[交互边界](components.md#组件库的可复用行为)及[自定义数据模板](data.md#为虚拟视口提供自己的模板)。
- [仓外库](../tests/widget-lib/src/ChoiceList.rui)只依赖 Rui 和构建期 rui-build；业务方提供片段并决定是否采纳。另一个[视口消费者](../tests/consumer/src/VirtualParts.rui)使用 Kit 的公开宿主和十万项顺序表。滚动不预建十万行模板。紧凑路径的 `compact_resize_reports_the_adjacent_pair_once_and_does_not_activate_a_header` 额外检查重复移动、相邻列尺寸、排序和选择。真实应用测试覆盖 Monitor、Tint、Workbench、Notes。
- 辅助树检查基于 GPUI 测试窗口，关联依赖原生可用的展开状态、活动后代、语义容器与可读名称；不声称任意节点间建立了平台 controls 关系。中文输入法实机选词、物理跨屏、VoiceOver 实听和 Windows 桌面发布验证不在本报告中冒充通过。产物复核是独立的自动检查，不是外部评审人签字。

## 复跑

在仓库或源码包根目录用 bash 运行；日志需是未过滤的新结果。静态模式不执行用例，不能据此单独认定验收通过。

```bash
set -euo pipefail
mkdir -p target
cargo fmt --all -- --check
python3 -B .github/scripts/test_kit_audit.py
cargo test --locked --workspace --features rui-consumer-tests/binding-probe --no-fail-fast 2>&1 | tee target/kit-tests.log
cargo clippy --locked --workspace --all-targets --features rui-consumer-tests/binding-probe,rui-consumer-tests/profile-updates,cargo-rui/embedded-source -- -D warnings
cargo doc --locked --no-deps -p rui-kit
python3 -B .github/scripts/kit_audit.py --rustdoc target/doc/rui_kit --results target/kit-tests.log
cargo build --locked -p cargo-rui --features embedded-source
python3 -B .github/scripts/embedded.py target/debug/cargo-rui target
```

## 2026-12-25 性能对照

A 为 `7a5834e`，B 为本次工作树。两侧独立 Cargo 目标目录，复制同版 Monitor 交互负载及宽表、变高表测试到 A，不把只针对新接口的测试编译进 A。Release，GPUI 测试平台，Monitor 640 × 540、默认缩放、固定 demo 数据、不读取系统进程。Monitor 的搜索从 TextField 换成 SearchField，不能把全部差值归因于核心。构建结束后串行 ABBA、BAAB，每侧四次取各分位数的中位数。事先约定 P50 增幅超过 15% 或 P95 超过 25% 且绝对增加超过 50 µs、无关构建增加、分配增加超过 10% 时追查；P99 只作诊断。首次基线构建共用缓存失败，改用隔离目录，两边成功构建后才采样。

`cargo test --release --locked -p rui-monitor measure_monitor_interactions -- --ignored --nocapture`；每阶段去掉 10 次预热，各 100 次，滚动 300 次。网格用 `cargo test --release --locked -p rui-kit --test grid -- --ignored --nocapture --test-threads=1`。以下为端到端模拟交互耗时（微秒），不是输入到显示器呈现的物理延迟。

| 场景 | A P50 / P95 / P99 | B P50 / P95 / P99 |
| --- | --- | --- |
| 稳定快照 | 199 / 208.5 / 210 | 214 / 224.5 / 226 |
| 新快照 | 769.5 / 816.5 / 829.5 | 802 / 838 / 870.5 |
| 排序 | 819.5 / 832 / 835.5 | 868.5 / 888.5 / 892 |
| 按下 | 361 / 367.5 / — | 384.5 / 395 / — |
| 松开 | 457.5 / 467 / — | 482 / 494.5 / — |
| 筛选 | 670.5 / 700.5 / 702.5 | 710.5 / 733.5 / 737 |
| 滚动 | 353 / 360.5 / 363 | 375 / 383 / 384 |
| 十万行变高表 | 776.5 / 792.5 / 798 | 785 / 801.5 / 806 |
| 512 列，关闭辅助树 | 119 / 151 / — | 115.5 / 147.5 / — |
| 512 列，开启辅助树 | 122.5 / 155 / — | 124.5 / 157.5 / — |

两边稳定快照 100 次，网格、表格构建均为零；排序按下 100 次，表格构建为零；滚动 300 次，网格构建 300 次，表格构建和格式化为零。宽表打开辅助树时仅构造 3 个表头、9 个单元格。Monitor 有小幅变慢，滚动 P95 增加 22.5 µs（6.2%），未触发上述调查阈值。没有消除 GPUI 全窗绘制。

`cargo run --release --locked -p rui-consumer-tests --example frame_cost -- grid 300`，另跑 list、cached。分配次数/字节：grid 368/76494 → 367/76630，list 206/38476 → 205/38420，cached 125/13536 → 118/13240。三场景尾段堆漂移分别为 6144、6144、0 字节，前后相同。另在 macOS 以 ABBA 各跑 6000 次，约每 35 ms 采子进程 RSS，取中间一半样本的中位数再对同版本取中位数：grid 36064 → 36144 KiB，list 26992 → 27120 KiB。cached 的根构建只有 100 次，无法取得足够 RSS 样本，未计。RSS 不是物理内存占用，也不代表 Metal 资源。这组初测在后续补充指针专用 Esc、空描述、虚拟行捕获回归与测试探针前完成，不能代替最终平台实测。

### 独立复审前工作树复测

在 A、B 使用完全相同的 `examples/monitor/src/interaction.rs` 与 `interaction/phases.rs` 重建 Release，再各跑四轮相反顺序。关闭插桩：稳定快照 P95 212 → 226、新快照 811.5 → 819.5、排序 823.5 → 880、筛选 689.5 → 724、滚动 355.5 → 378.5 µs（P50 347 → 374，P99 358 → 381）。排序按下 362.5 → 390.5、松开 463 → 491.5 µs。排序是两次事件，总差 56.5 µs、约 6.9%，未超过相对阈值。保留首轮与复测两组，不挑较快一组。

单独设置 `RUI_MONITOR_PHASES=1` 复跑相同测试。仅测试程序包裹 Monitor；记录根请求布局至预绘制入口（含宿主穿插的工作）、子树预绘制、子树生成绘制指令的墙钟时间。滚动每轮 300 个样本。单位 µs，P50 / P95：

| 阶段 | A | B |
| --- | --- | --- |
| 请求布局至预绘制 | 42.08 / 42.63 | 47.04 / 47.27 |
| 预绘制 | 150.50 / 151.63 | 152.54 / 153.12 |
| 绘制 | 89.00 / 90.63 | 92.92 / 93.35 |

差异分布在多个阶段，不能把各自的分位数相加，更不能把全部差额归给 GPU、某个组件或事件派发。插桩不进入应用构建。

生命周期专项：Release 单进程 `lifecycle::repeated_window_lifetimes` 循环开关 200 对模拟窗口，逐轮检查挂载与销毁、任务取消、迟到回写和弱根释放。第 20 对关闭后 RSS 13664 KiB，第 180 和第 200 对均为 13888 KiB。是该测试进程的读数，不推断系统窗口内存。另用 `authoring::region_reports_distinct_geometry_and_replaces_resources_after_paint` 检查重订阅与资源释放；`authoring::focus_request_and_horizontal_clip_follow_scale_and_disable` 测试 1、1.25、1.5、2 倍缩放、水平裁剪、键盘激活与禁用目标。

### 独立复审后复测

沿用上面的 A 侧 Release 可执行文件，重建修复后的 B。工作区、SDK 与编译退出后串行跑 ABBA、BAAB，不开阶段插桩，不剔除慢轮。四轮分位数中位数（µs，P95，A → B）：

- Monitor 稳定快照 195 → 206.5，新快照 772 → 790，排序 799.5 → 856.5，筛选 681 → 708.5，滚动 344 → 369。排序与滚动分别慢约 7.1%、7.3%，未触发预设调查阈值。稳定快照没有网格或表格重建，滚动未重建表格、未重新格式化。
- 十万行变高表 767.5 → 774.5；512 列关闭辅助树 141 → 139，开启辅助树 148.5 → 148（仅 3 个表头、9 格）。grid、list、cached 每次分配次数分别 368 → 365、206 → 205、125 → 118，尾段堆漂移仍为 6144、6144、0 字节。
- 另跑 Release `lifecycle::repeated_window_lifetimes`，200 对模拟窗口释放断言通过；第 20、180、200 对后 RSS 分别为 13840、14080、14096 KiB。不将 RSS 波动解释为零泄漏证明。
