# Rui Kit 组件索引

[框架接入](../README.md) · [核心标签](components.md#内置控件) · [自己封装组件库](architecture.md#自己封装库)

在应用普通依赖中增加 `rui-kit = { path = "../rui/crates/rui-kit" }`。从 `rui_kit` 根模块导入组件，不需注册额外标签、主题或事件。下面的受控表单可直接用作根组件 `src/App.rui`：

```jsx
use rui_kit::{Checkbox, FormField, Panel, Switch};

#[derive(Default)]
struct State {
    sync: bool,
    wifi_only: bool,
}

impl State {
    fn sync(&mut self, value: bool) { self.sync = value; }
    fn wifi_only(&mut self, value: bool) { self.wifi_only = value; }
}

fn App() -> View {
    let locked = !state.sync;
    return (
        <Panel>
            <Switch label="自动同步" checked={state.sync} onChange={State::sync}/>
            <FormField label="网络" hint="开启同步后可修改">
                <Checkbox label="仅使用 Wi-Fi" checked={state.wifi_only} disabled={locked} onChange={State::wifi_only}/>
            </FormField>
        </Panel>
    );
}
```

## 公开组件

`rui_kit` [公开导出](../crates/rui-kit/src/lib.rs) 39 个跨平台组件（含可单独导入的 `AccordionItem`），另有 Windows 专用 `TitleBar`。不计核心标签、数据类型、样式变体和私有子零件。实现分类与迁移标准见[核心能力清单](core-capabilities.md)。带有[默认值](components.md#组件属性默认值)的属性可以省略。比如 `<Button label="保存" onClick={State::save}/>` 即可使用中等尺寸的普通按钮。需要时再增加 `variant={ButtonVariant::Primary}` 或 `loading={state.saving}`。无须传入一串 `false`。

| 类别 | 组件 | 属性与行为 |
| --- | --- | --- |
| 动作 | [Button](../crates/rui-kit/src/actions/Button.rui) | 必填 `label`、`onClick`。可选 `variant`、`size`、`disabled`、`outline`、`loading`。`ButtonVariant` 有 `Default`、`Primary`、`Secondary`、`Danger`、`Quiet`、`Ghost`、`Link`、`Text`；`ButtonSize` 有 `XSmall`、`Small`、`Medium`、`Large`。旧名 `Variant` 仍可用。 |
| 窗口 | [TitleBar](../crates/rui-kit/src/title_bar.rs) | Windows 专用，与 [custom_titlebar](windows.md) 配套。高度 48，`leading` 为可拖动内容，`actions` 在系统按钮左侧。空间充足时默认插槽居中，窄窗优先保留右侧系统按钮。 |
| 表单 | [TextField](../crates/rui-kit/src/forms/TextField.rui) | 必填 `value`、`onInput(String)`；可选 `label`、`placeholder`、`onSubmit`、`size`、`invalid`、`readonly`、`disabled`。`label` 优先于占位文字作为辅助名称。 |
| 表单 | [SearchField](../crates/rui-kit/src/forms/SearchField.rui) | 必填 `label`、`value`、`onInput(String)`；可选 `placeholder`、`clear_label`、`onSubmit`、`readonly`、`disabled`。 |
| 表单 | [FormField](../crates/rui-kit/src/forms/FormField.rui) | `label` 和控件插槽必填，`hint`、`error: Option<String>` 可选。非空白错误优先，否则显示非空白提示。标题和当前消息作为独立的可换行文本进入辅助树，切换消息不增加 Tab 停靠点。仍需给子控件传 `label`；不代做校验、不自动关联或保证朗读。 |
| 表单 | [Checkbox](../crates/rui-kit/src/forms/Checkbox.rui) | `label`、`checked`、`onChange(bool)` 和可选 `disabled`。`indeterminate={true}` 优先显示半选；此时激活请求 `true`，是否接受由父级决定。 |
| 表单 | [Switch](../crates/rui-kit/src/forms/Switch.rui) | `label`、`checked`、`onChange(bool)` 和可选 `disabled`；面向即时开关设置，保留独立的 Switch 语义。 |
| 表单 | [RadioGroup](../crates/rui-kit/src/forms/RadioGroup.rui) | 垂直单选组，`label`、`items`、`value`、`onChange(String)`。方向键移动并选择。 |
| 导航 | [Tabs](../crates/rui-kit/src/navigation/Tabs.rui) | 水平页签栏，参数同单选组。左右键移动焦点，Enter 或空格激活；内容区域与挂载策略由父组件管理。 |
| 布局 | [Panel](../crates/rui-kit/src/layout/Panel.rui) | 由 `panel` 与 `radius_lg` 控制背景和圆角，内容插槽必填，支持可选 `header` 和 `footer` [命名插槽](components.md#命名插槽)。 |
| 布局 | [Accordion](../crates/rui-kit/src/layout/Accordion.rui) | `label` 命名折叠组，默认插槽放 `AccordionItem`。见[受控折叠组](#受控折叠组)。 |
| 布局 | [AccordionItem](../crates/rui-kit/src/layout/AccordionItem.rui) | 每项必填 `label`、`open`、`onOpenChange(bool)` 和内容插槽；`disabled` 默认 `false`。 |
| 文字 | [Label](../crates/rui-kit/src/feedback/Label.rui) | 必填 `text: String`。继承父级字体与颜色，单行截断；GPUI 无障碍节点的 value 保留全文。空白不生成文字节点，不占用 Tab。 |
| 反馈 | [Progress](../crates/rui-kit/src/feedback/Progress.rui) | `label` 和 `value: f32`，数值为百分比，限制在 0–100，NaN 按零处理。 |
| 反馈 | [EmptyState](../crates/rui-kit/src/feedback/EmptyState.rui) | 必填 `title`，可选 `description` 和操作插槽。典型用法是搜索或列表为空时提供创建、重试操作。 |
| 表单 | [TextArea](../crates/rui-kit/src/forms/TextArea.rui) | 与 `TextField` 相同的受控接口，以 `height: f32` 替代 `size`，默认 120、最小 40。Enter 换行，⌘Enter 或 Ctrl+Enter 提交。 |
| 选择 | [Select](../crates/rui-kit/src/overlay/Select.rui) | `label`、`items: Vec<Choice>`、`value`、`onChange(String)` 和可选 `disabled`。高亮与已选值独立，方向键跳过禁用项，确认才发事件。 |
| 弹窗 | [Dialog](../crates/rui-kit/src/overlay/Dialog.rui) | `open`、`title`、`onDismiss` 和内容插槽。Esc 和遮罩只请求关闭；父级接受关闭时恢复焦点。 |
| 弹窗 | [Drawer](../crates/rui-kit/src/overlay/Drawer.rui) | 和 Dialog 共用接口与焦点栈。右侧贴边，高度随窗口，宽度不超过 360 逻辑像素；内容超高可滚动。 |
| 表单 | [ColorPicker](../crates/rui-kit/src/forms/ColorPicker.rui) | `label`、`value: u32`（低 24 位 RGB）、`onChange(u32)`，可选 `disabled`。三个通道分别支持键盘和拖动，不改变父级未接受的值。 |
| 提示 | [Tooltip](../crates/rui-kit/src/overlay/Tooltip.rui) | `text`、触发内容插槽，`delay_ms` 默认 500。`disabled` 只关闭提示，不禁用插槽内的按钮。 |
| 弹层 | [Popover](../crates/rui-kit/src/overlay/Popover.rui) | `label`、`open`、`onOpenChange(bool)`、`trigger` 和默认内容插槽，可选 `disabled`。非模态。 |
| 菜单 | [DropdownMenu](../crates/rui-kit/src/overlay/DropdownMenu.rui) | `label`、`items: Vec<Choice>`、`onSelect(String)`、默认插槽以及可选 `disabled`。插槽提供下拉按钮内容。 |
| 菜单 | [ContextMenu](../crates/rui-kit/src/overlay/ContextMenu.rui) | 参数同 DropdownMenu，插槽内容为右键区域。 |
| 反馈 | [Toast](../crates/rui-kit/src/feedback/Toast.rui) | `open`、`message`、`onDismiss`，可选 `dismiss_label`。窗口右下角的单条通知，不自动计时或堆叠。 |
| 数据 | [VirtualList](data.md) | `rows: Rows`、`value`、`onChange(String)`，可选 `height`、`label`（整体无障碍名称）、`disabled`。等高文本行，按业务键选中。 |
| 数据 | [DataGrid](data.md#datagrid多选与单元格编辑) | 行列虚拟化、按业务键受控多选。可用 `row_heights` 指定例外行高、`cell_renderer` 自定义单元格展示。提供 `onEdit` 后可在固定编辑栏编辑单元格；提交只是请求。 |
| 数据 | [Table](data.md) | 同 VirtualList，另需 `headers: Vec<String>`，固定表头，默认等宽。可选 `resizable` 调列宽，`sort` 与 `onSort` 实现受控排序。 |
| 数据 | [Tree](../crates/rui-kit/src/data/Tree.rui) | `label`、`items: TreeNodes`、`value`、`onChange(String)`，可选 `height`，默认 240。展开状态按业务 ID 保留。 |
| 布局 | [SplitPane](../crates/rui-kit/src/layout/SplitPane.rui) | `label`、`first` 命名插槽和默认插槽。可选 `vertical`、`initial`、`min_first`、`min_second`。 |
| 布局 | [Separator](../crates/rui-kit/src/layout/Separator.rui) | 装饰分隔线，默认横向，`vertical={true}` 为竖线，使用主题 `edge`。 |
| 资源 | [Icon](#内置图标) | 内置 `name` 与自有 SVG `path` 二选一。可选 `size`（默认 16）、`color`（默认主题 ink）、`label`（空值表示装饰）。 |
| 导航 | [Breadcrumb](../crates/rui-kit/src/navigation/Breadcrumb.rui) | 必填 `label: String`、`items: Vec<Choice>`、`onSelect(String)`。末项是当前位置，前面的项可各自禁用，默认可用。 |
| 导航 | [Pagination](../crates/rui-kit/src/navigation/Pagination.rui) | 必填 `label: String`、`page: usize`、`pages: usize`、`onChange(usize)`。`disabled` 默认 `false`。 |
| 反馈 | [Loading](../crates/rui-kit/src/feedback/Loading.rui) | 只需 `label: String`，同时作为可见文字和辅助名称。表示进度未知，不接收百分比。 |
| 反馈 | [Skeleton](../crates/rui-kit/src/feedback/Skeleton.rui) | 装饰占位。`height: f32` 默认 16，`width: Option<f32>` 默认 `None`（占满可用宽度），可直接写 `width={180.}`。 |
| 选择 | [Combobox](../crates/rui-kit/src/forms/Combobox.rui) | 必填 `label: String`、`items: Vec<Choice>`、`value: String`、`onChange(String)`。`placeholder` 默认「搜索…」，`empty` 默认「没有匹配项」，`readonly` 和 `disabled` 默认 `false`。 |
| 选择 | [DatePicker](../crates/rui-kit/src/overlay/DatePicker.rui) | 必填 `label: String`、`value: Date`、`onChange(Date)`。`min`、`max` 均为 `Option<Date>`，默认 `None`，`disabled` 默认 `false`。 |
| 表单 | [Slider](../crates/rui-kit/src/forms/Slider.rui) | 水平单滑块。必填 `label: String`、`value: f32`、`onChange(f32)`。`min`、`max`、`step` 均为 `f32`，默认 0、100、1；`disabled` 默认 `false`。 |
| 表单 | [NumberInput](../crates/rui-kit/src/forms/NumberInput.rui) | 必填 `label: String`、`value: f64`、`onChange(f64)`。`min`、`max`、`step` 均为 `f64`，默认 0、100、1；`readonly`、`disabled` 默认 `false`。 |

### 控件尺寸和状态

`Button` 和 `TextField` 共用 `ControlSize`（也可写 `ButtonSize`），默认 Medium。自定义组件可直接读取 `size.button_metrics()` 或 `size.field_metrics()`，两者都返回 `ControlMetrics { height, padding_x, font_size }`。下表依次是高度、单侧水平内边距、字号，单位为逻辑像素。

| 尺寸 | Button | TextField |
|---|---|---|
| XSmall | 20 / 4 / 12 | 20 / 4 / 12 |
| Small | 24 / 8 / 14 | 24 / 8 / 13 |
| Medium | 32 / 10 / 14 | 32 / 10 / 14 |
| Large | 32 / 12 / 16 | 36 / 14 / 16 |

Large 按钮与 Medium 等高，不能用它的高度推算同档输入框。`TextArea` 使用 Medium 的内边距（横向）和字号，高度单独设置。`Link` 和 `Text` 是视觉变体，不自动打开链接。

`loading` 保持原来的文字占位和辅助名称，显示三点动画。加载和禁用都阻止激活与悬停反馈。普通按钮保留淡色 1px 边框，显式 `outline` 保留 `edge` 边框；主按钮和危险按钮淡化各自的底色，次要按钮保留 `secondary` 填充，`Ghost`、`Link`、`Text` 不增加背景或边框。危险按钮以 `on_danger` 文字配 `danger_surface` 底色。

`Checkbox` 使用 14px 字号、1.25 倍行高，16px 方框对齐首行。勾选和半选标记通过 [Rui 动画接口](motion.md) 使用 180ms 响应的弹簧淡入淡出；取消时保留原标记到淡出结束。`Switch` 使用 36×20 轨道和 16px 滑块，标签行高 20px。滑块跟随父组件给出的 `checked`，连续反向时从当前位置和速度继续；首帧、禁用或系统要求减少动态效果时直接定位。弹簧响应参数为 280ms，不是固定播放时长。

需要给输入框附上错误说明时，显式传入 `label={FormField::accessible_label("姓名", error.as_deref())}`，让可访问名称随错误改变。使用同一个错误值时先在函数里计算名称，再把错误交给 FormField。它不建立系统级 described-by，也不保证主动播报。见[工作台](../examples/workbench/src/Workbench.rui)。

`TextField` 的 `invalid` 仅表示错误外观，错误说明由 `FormField` 提供。只读、禁用和输入法切换遵循[核心输入协议](components.md#受控输入条件与列表)。`onSubmit` 可传方法或转发可选回调。输入框的 `input_border`、`ring_color` 和 `surface` 与面板独立。`radius` 和 `radius_lg` 为逻辑像素，非有限值、负数按零处理。

搜索筛选可直接使用 [Monitor](../examples/monitor/src/Monitor.rui) 的写法：

```jsx
<SearchField label="筛选进程" placeholder="名称或 PID"
    value={state.query.clone()} onInput={State::search}/>
```

非空且可编辑时显示清空按钮。单击或键盘激活按钮会把焦点交还编辑器；编辑器内按 Esc 也可请求清空。两者都通过 `onInput` 提交空字符串，由父级决定是否接受。输入法组字时不发清空请求。可用 `clear_label` 覆盖默认辅助名称“清空搜索”。

## 内置图标

```jsx
use rui_kit::Icon;

fn Tools() -> View {
    return (
        <div class="flex items-center gap-2">
            <Icon name="rui:search" size={18.} label="搜索" />
            <Icon name="rui:settings" color={0x2563eb} />
            <Icon name="rui:table-2" size={18.} />
        </div>
    );
}
```

`name` 只接受 `rui:` 开头的静态名称。图标来自 Lucide 标准版，不包含 Extended 或 Lab。Rui Kit 在编译期只展开引用到的 SVG，不需要下载、注册资源表或加载图标字体。名称拼错、同时传 `name` 和 `path`、缺少来源都会构建失败。切换有限个内置图标可用 `{#if}` 分支；动态切换[应用自有 SVG](components.md#图片与图标)用 `path`。核心 `rui::Icon` 和 `<icon/>` 不依赖 Kit，也不解析内置名称。

Kit 控件也使用同一套图标，例如表头的排序箭头、树的展开标记、复选框的勾选与半选、日期翻页和标题栏按钮。它们是装饰，名称和状态由所属控件提供，不额外占用焦点。可参考[工作台](../examples/workbench/src/DataDesk.rui)和[色笺](../examples/tint/src/Palette.rui)的复制反馈；应用图标和系统托盘图标仍单独配置。

在匹配版本的脚手架项目中，编辑器可补全 `name="rui:…"`。当前锁定 `lucide-static@1.96.0`，目录包含别名，名称数不是独立图形数。分发使用这些图标的产品时，请随附 [Lucide 与 Feather 许可声明](../crates/rui-kit/LICENSE-Lucide)，也可通过 `rui_kit::Icon::LICENSE` 在应用中展示。

## 主题和工作台

**先检查颜色，再验证交互。** 在应用的主题测试中调用 `let issues = theme.contrast_issues(); assert!(issues.is_empty(), "{issues:?}");`。每条 `ContrastIssue` 指出前景、背景令牌名（`foreground` / `background`）、实际比值 `ratio` 和目标值 `minimum`。它不会改色，也不需要在逐帧渲染中调用。

Rui Kit 对[指定的不透明颜色组合](../crates/rui-kit/src/theme/contrast.rs)按 sRGB 相对亮度计算对比度：正文、次要文字、普通占位符、操作文字等目标为 4.5:1；禁用文字和焦点环为 3:1。通过不代表整页无障碍达标。半透明填充、自定义背景、组件叠加和真实读屏仍需单独验证。

「主题对照」下方的两组项目名称输入框和清空按钮共享同一份状态，可以逐项检查：

| 操作 | 预期结果 |
|---|---|
| 切换尺寸 | 两组输入框与清空按钮同时切换，进度按钮保持 Medium。 |
| 禁用预览操作 | 输入框不可聚焦或编辑，禁用底色和文字优先于错误边框，错误说明保留。 |
| 只读输入 | 输入框保留焦点和选择能力，不接受写入；示例同时禁用清空操作。 |
| 开启加载或描边 | 加载时清空按钮保留名称和占位，不响应激活；描边不解除禁用。 |
| 清空名称，再输入有效内容 | 两组同时更新错误文字、边框与带浅色或深色前缀的辅助名称。 |

在源码根目录运行 `cargo run --locked -p rui-workbench`。工作台是普通应用，其[主模板](../examples/workbench/src/Workbench.rui)展示自定义主题、按键切换、嵌套对照和事件反馈。在「主题对照」中，左侧主题色同时作用于两块预览，各自使用该色的浅色版和深色版。右上角深色模式只改变工作台外层。任务达到 100% 时增加按钮保持禁用色；进度条和开启的开关仍显示所选强调色。[测试](../examples/workbench/src/tests.rs)直接核对每块面板内的 GPUI 绘制结果。

以下无状态组件 `src/ThemeDemo.rui` 只为第一个面板覆盖配色。使用 `Theme::light()`、`Theme::dark()` 或自定义 `Theme { accent: 0x087762, accent_hover: 0x065f50, ..Theme::light() }`。默认采用 GPUI Kit 风格的 neutral/shadcn 浅色桌面 token，支持 `radius`、`radius_lg`、`panel`、`input_border`、`switch`、`switch_thumb`、`tab_*` 等可扩展字段。颜色是 0xRRGGBB；改变强调色时一并检查悬停、禁用和前景色的对比度。

```jsx
use rui_kit::{Panel, Theme};

fn ThemeDemo() -> View {
    return (
        <div class="flex flex-col gap-4">
            {#provide Theme::dark()}
                <Panel><text>局部深色</text></Panel>
            {/provide}
            <Panel><text>外层配色</text></Panel>
        </div>
    );
}
```

把提供块放在根容器的第一层，包住应用内容即可统一设置。业务布局可用 `Theme::current()` 读取相同色值；已有显式颜色、系统菜单和底层编辑器内部绘制不自动替换。切换主题不会重建输入实例。[渲染上下文](components.md#渲染上下文)也可用于组件库以外的自定义类型。

## 受控选择与焦点

`onChange` 只是请求，父组件决定是否接受；重绘读取父组件给出的 `checked` 或 `value`。禁用的选择控件不发送事件，左键点击也不应激活外层可点击容器。

下拉框、单选组和页签共用 [Choice](../crates/rui/src/primitives/choice.rs)。`items` 接收 `Vec<Choice>`，例如 `vec![Choice::new("local", "本地"), Choice::new("remote", "远程").disabled(true)]`。`value` 和回调载荷使用稳定的 `String` ID，不使用位置或显示文本。不同组可以复用 ID；同一组重复 ID 会显示诊断，不挂载有歧义的选项。未命中时不自动选第一项。Tab 在组之间移动，方向键跳过禁用项；重新激活已选项不触发变更。

参考[多控件消费方](../tests/consumer/src/Preferences.rui)、[交互回归](../tests/consumer/src/kit.rs)、[绘制验证](../crates/rui-kit/tests/progress.rs)和[片段库表单](../examples/notes/src/Notes.rui)。这些测试不能代替系统读屏和真实输入法验收。

## 受控折叠组

可以把本文开头的网络选项放进折叠组。再导入 `use rui_kit::{Accordion, AccordionItem};`，给 `State` 增加 `advanced: bool` 和方法 `fn advanced(&mut self, open: bool) { self.advanced = open; }`：

```jsx
<Accordion label="同步设置">
    <AccordionItem label="高级设置" open={state.advanced} onOpenChange={State::advanced}>
        <Checkbox label="仅使用 Wi-Fi" checked={state.wifi_only} onChange={State::wifi_only}/>
    </AccordionItem>
</Accordion>
```

- 标题是按钮，显示文字同时作为辅助名称。点击、Enter 或空格请求反转 `open`，父级不接受就保持原状。多项可分别用布尔值控制，也可用一个 `Option` 保存唯一展开项的业务 ID。循环生成时使用稳定的业务键，不依赖标题或位置。
- Tab 和 Shift+Tab 按布局顺序经过可用标题和展开区内的控件。`disabled` 只禁用标题，不强制折叠，也不禁用内容；要禁止编辑，请分别设置内容控件的状态。
- 折叠时内容不参与布局、Tab 导航和无障碍树。插槽仍由调用方构造；需要卸载时，在项内用 `{#if state.advanced}` 包住内容。见[焦点、事件和主题回归](../crates/rui-kit/tests/accordion.rs)。

## 任务记录与加载

在工作台「状态反馈」的[任务记录](../examples/workbench/src/History.rui)中翻到第 2 页，打开再关闭「模拟加载」，页码不变。点击路径中的「任务记录」回到首页。以下 `.rui` 片段沿用示例中的 `path` 和 `State`，`path` 的末项是当前页。

```jsx
<Breadcrumb label="任务记录路径" items={path} onSelect={State::navigate}/>
{#if state.loading}
    <Loading label="正在加载任务记录"/>
    <Skeleton/>
{/if}
<Pagination label="任务记录页码" page={state.page} pages={12usize} disabled={state.loading} onChange={State::page}/>
```

- 点击可用的路径按钮或翻页按钮，也可用 Tab 聚焦后按 Enter 或空格。`Breadcrumb` 只发送前面各项的业务 ID，不自动导航。在 `Choice::new(...)` 后加 `.disabled(true)` 禁用单项，末项始终是文字。
- `Pagination` 从 1 开始，`pages` 是总页数。零页不显示，越界页码只在显示时限制到有效范围，不回写父级。当前页、不可用的上一页或下一页、禁用状态均不发变更。
- `Loading` 和 `Skeleton` 不接收焦点，不发事件。父级负责切换内容和禁用操作。占位尺寸限制在 1–4096 逻辑像素，宽度不超过父容器；非有限值按默认值处理。

## 排期与受控输入

工作台「排期」的[任务排期](../examples/workbench/src/Schedule.rui)用 `teams` 提供团队选项，日期初值为 `Date::constant(2028, 2, 28)`。两个工时控件共用 `state.hours: f32`，`State::exact` 将收到的 `f64` 转回 `f32`。以下片段保留示例的半小时步长：

```jsx
<Combobox label="负责团队" items={teams.into()} value={state.team.clone()}
    readonly={props.readonly} disabled={props.disabled} onChange={State::team}/>
<DatePicker label="开始日期" value={state.day} disabled={props.disabled} onChange={State::day}/>
<Slider label="工时滑块" value={state.hours} min={0.5} max={12.} step={0.5}
    disabled={props.disabled || props.readonly} onChange={State::hours}/>
<NumberInput label="预计工时" value={f64::from(state.hours)} min={0.5} max={12.} step={0.5}
    readonly={props.readonly} disabled={props.disabled} onChange={State::exact}/>
```

四个控件都只请求变更，父级不更新 `value` 就保留原值。禁用时不发送请求。

- **Combobox**：点击、输入或按 ↑/↓、Enter 展开。按选项文字做不区分大小写的子串匹配，↑/↓ 循环高亮并跳过禁用项。点击选项或按 Enter 才提交 ID，不接受自由文本。Esc、失焦或点击外部丢弃查询；未命中 `value` 时不自动选中首项。
- **只读与禁用**：将已展开的 Combobox 切为 `readonly` 会收起浮层、丢弃查询并恢复父组件给定的选项文字，不发出变更。原生输入仍可聚焦、选择和复制，不再提供展开或写入动作。`disabled` 优先于只读，连焦点也不可用。两种状态都能接收父组件的新值。[排期示例](../examples/workbench/src/Schedule.rui)将团队和工时输入一起设为只读，同时禁用可改写同一工时的 Slider；开始日期仍能修改。
- **DatePicker**：`rui_kit::Date` 即 `jiff::civil::Date`，只选单日。点击或按 Enter、空格、↓ 展开；左右移一天，上下移一周，Home/End 到周日/周六，PageUp/PageDown 翻月，加 Shift 翻年。日历顶部按钮也可翻月或翻年。浏览只移动光标，点击日期或按 Enter、空格确认，Esc 或点击外部取消。上下限含当天，可直接传 `Date`；外部值越界只限制光标，不改写原值，`min > max` 时禁用。
- **Slider**：点击轨道或拖动滑块即可请求变更，不必等到松手。方向键移动一档，PageUp/PageDown 增减十档，Home/End 到两端。
- **组合编辑**：[Tint](../examples/tint/src/Palette.rui) 在打开 Drawer 时建立当前色组的草稿，ColorPicker 只写草稿。取消、Esc 或遮罩关闭不改已应用的值；应用后预览、色卡和 CSS 导出读取同一色组。只在当前会话保留。
- **NumberInput**：输入只改草稿，Enter 或失焦提交，Esc 撤销。无效草稿直接提交时恢复原值。点击加减按钮或按 ↑/↓ 步进；只读时隐藏按钮，不提交变更。外部值或范围变化、切到只读或禁用都会清除草稿。

两个数值控件都从 `min` 起按 `step` 对齐，末档可短于一步。范围须有限且 `min < max`，步长须有限、为正且能区分相邻值，否则显示诊断。可在排期中输入 `6.7` 后按 Enter，观察滑块和摘要同步为 `6.5` 小时。参见[工作台的 GPUI 窗口测试](../examples/workbench/src/tests.rs)。

## 扩展约定

- **公共 API 与目录分开。** [入口](../crates/rui-kit/src/lib.rs)只导出支持的组件和类型。按使用职责将模板与原生实现放在同一区域，简单组件单文件；出现成套子控件、独立状态或多个专属模块时再拆组件子目录。不为每个控件创建空的 styles、hooks 或 types。
- **先组合，再补原语。** 用模板组合插槽和现有标签；需要编辑、键盘选择、滑轨、浮层或拖动时，优先使用 [Rui 公开原语](components.md#组件库的可复用行为)。只有缺少平台行为才适配 GPUI，模板与原生实现都暴露 `Props + render`，通用编译器不根据组件名选择行为。
- **默认视觉与可配置属性分开。** [主题](../crates/rui-kit/src/theme.rs)提供 GPUI Kit 风格的中性桌面 token，并额外提供圆角、面板、输入边框、Switch、Tab 和焦点环字段；[选择协议](../crates/rui/src/primitives/choice.rs)管理组内身份和交互约束。Button 暴露 `variant`、`size`、`outline`、`loading` 等模板属性，组件默认绘制遵循 GPUI Kit 的 32px 中等控件、6px 圆角和状态色，但应用可覆盖所有主题 token。
- **新增交互组件必须验证实际消费。** 用普通 `.rui` 父组件验证载荷、重绘、禁用和键盘操作；列表型控件还需检查重排、重复键和焦点。不把只生成了模板或只有外观的组件列为已支持。

### 第三方组件如何沿用 Kit

[Table](../crates/rui-kit/src/data/Table.rui) 给 DataGrid 传 `header_part` 和 `on_header`，应用决定排序。[Tree](../crates/rui-kit/src/data/Tree.rui) 通过 TreeBody 投影可见分支，给 VirtualList::Projected 传行模板。第三方直接使用[两个公开宿主](data.md)，不需要私有视口。

可在[独立组件库](architecture.md#自己封装库)中直接组合 `Accordion` 等大写组件。库自行依赖并导入 Kit，只向应用公开自己的组件模块。只有要让应用直接使用新的小写标签时，才需要注册标签契约。不要依赖 Kit 的私有 utility 名称或内部模块路径。

| 设计检查 | 建议做法 |
| --- | --- |
| 深色、浅色与局部覆盖 | 在渲染时读取最近的 `Theme::current()`。普通文字用 `ink`，面板用 `panel` 和 `radius_lg`，主操作用 `accent` 和 `on_accent`。在同一窗口嵌套两套主题检查实际绘制，不缓存全局配色。 |
| 交互状态 | 优先复用 Kit 控件。自绘标题对齐中等控件的 32px 高度、14px 字号与 `radius`；用 `subtle` 表示悬停、`ring_color` 区分键盘焦点。禁用或加载时不要只改颜色，检查鼠标和键盘均不会重复提交。只读与禁用分开；错误同时给出文字说明。 |
| 无障碍和身份 | 提供可辨认的名称并暴露当前状态，图标不能是唯一提示。原生适配器给每个交互节点使用不同的 `scope.click_id` 站点；检查正反向 Tab、激活键、折叠内容和禁用项。GPUI 辅助树测试不能替代系统读屏验收。 |

## 树导航与双栏布局

`Tree` 的 `disabled={true}` 禁用整棵树的选择与展开操作，保留展开路径、选中项和滚动浏览。它不改写 `TreeNode::disabled`；重新启用后单项限制仍生效。工作台「文件」页的「禁用预览操作」同时控制目录树、文件表格、右键菜单和预览按钮，分栏宽度仍可调整。

同一窗口可以有多个选中项，但只有当前聚焦的数据控件向辅助功能报告活动项。弹窗中可按 Enter 展开目录或编辑网格；禁用持焦的数据控件后，Esc 仍能关闭弹窗。见[树、网格和表头共存回归](../crates/rui-kit/tests/grid.rs)。

[文件浏览示例](../examples/workbench/src/FileDesk.rui)用普通模板组合目录、分栏、可排序和可调列宽的表格、右键菜单与预览弹窗。下面的片段假设 `state.tree` 是 `TreeNodes::new([TreeNode::new("src", "源代码").children([TreeNode::new("icons", "图标")])])`，`state.folder` 是选中 ID，`State::folder` 接受新 ID。

```jsx
<div class="h-[320px] w-full">
    <SplitPane label="目录宽度" initial={180.} min_second={200.}>
        <fill name="first">
            <Tree label="目录" items={state.tree.clone()} value={state.folder.clone()} onChange={State::folder}/>
        </fill>
        <div class="flex flex-col gap-3">
            <text>文件</text>
            <Separator/>
            <text>{state.folder.clone()}</text>
        </div>
    </SplitPane>
</div>
```

`SplitPane` 填满已定尺寸的容器。默认左右排列，`vertical={true}` 改为上下排列。首栏偏好默认 240，两侧最小值默认各 80（逻辑像素）。拖动或聚焦分隔线后按对应方向键调节；空间不足时按两侧最小值之比临时分配，放大后恢复。偏好仅在连续挂载期间保留。

树的 ID 必须全树唯一且不能全为空白，折叠子树也会校验。`TreeNodes` 是共享快照，修改数据时重建，重排保留同一业务键的展开状态。点击箭头只展开或折叠，点击文字请求选择。上下键、Home、End 在可见可用项中导航；右键方向展开或进入子级，左键方向折叠或回到父级。折叠不会改写被隐藏的选择。禁用分支不能进入。等高行按可见范围挂载，测量高度时不创建树节点视图。请把 `TreeNodes` 保存在状态中，渲染时使用 `clone()`。同一快照只改变选中项时复用可见索引，二分定位光标；更换快照或展开、折叠时重建索引。比较 `TreeNodes` 不遍历节点：克隆同一快照相等，重建即不等；无效快照按错误消息比较。见[树回归](../crates/rui-kit/tests/tree.rs)。

同窗存在多个表格或列表时，建议给每个控件设置独立的 `label`，例如 `label="待审批订单"`。它只命名整个控件，不替代表头、行文字或选择值。模板与 Rust builder 可省略；直接构造 Rust `Props` 结构体时需补 `label: String::new()` 或具体名称。表格、列表和树复用行视图时，事件在触发时读取当前挂载实例的最新处理器；已触发的处理器排队后不会因下一次换绑而改变目标。见[数据回归](../crates/rui-kit/tests/data.rs)。

## 提示、命令菜单和通知

下面的模板片段取自[工作台](../examples/workbench/src/Workbench.rui)的用法。Popover 和 DropdownMenu 自带可聚焦的触发按钮；其触发内容放文字或图标，不要嵌套按钮。Tooltip 不自带按钮，也不能替代触发控件的辅助名称。

```jsx
<Tooltip text="恢复默认设置">
    <Button label="重置" onClick={State::reset}/>
</Tooltip>
<Popover label="键盘帮助" open={state.help} onOpenChange={State::help}>
    <fill name="trigger">快捷键</fill>
    <text>Esc 关闭弹层</text>
</Popover>
<DropdownMenu label="任务操作" items={state.actions()} disabled={state.disabled} onSelect={State::action}>更多操作</DropdownMenu>
<ContextMenu label="进度操作" items={state.actions()} disabled={state.disabled} onSelect={State::action}>
    <Progress label="任务进度" value={f32::from(state.progress)}/>
</ContextMenu>
{#if let Some(message) = &state.notice}
    <Toast open={true} message={message.clone()} onDismiss={State::dismiss}/>
{/if}
```

`State::help` 接收布尔值并更新 `state.help`。Esc 和外部点击请求关闭；若内容持焦则归还先前焦点。两个菜单共享命令列表，每次执行都发送业务 ID，不做单选去重。下拉按钮可用 Enter、空格或 ↓ 展开；右键菜单按指针定位，也可在区域获得焦点后按 Shift+F10。上下键跳过禁用项，Home/End 跳转，Enter 或空格执行，Esc 取消。没有可用命令时不打开。通知由父级负责清除，出现时不移动输入焦点。参见[弹层交互测试](../crates/rui-kit/tests/popups.rs)和[菜单与通知回归](../crates/rui-kit/tests/popups/commands.rs)。

两种菜单在 `disabled` 变为真时收起，不执行命令，重新启用也不会自行展开。禁用 ContextMenu 不会连带禁用插槽内容。Popover 则由父组件控制：禁用期间隐藏面板，不改写 `open`；如果不希望恢复后再次显示，禁用时由父组件同步清除 `open`。

## 弹窗和数据联动

[数据工作页](../examples/workbench/src/DataDesk.rui) 展示共享 `Rows`、下拉切换数据量、按列排序、受控选择、弹窗编辑和 SVG 图标。切换选中项时只克隆 `Rows` 句柄，不逐行重新创建。让 Dialog 持续挂载、只修改 `open`；父级决定接受还是拒绝 `onDismiss`。在弹窗内部使用 Select 时，第一次 Esc 先收起下拉框，第二次才请求关闭弹窗。插槽仍由声明方构建，若隐藏时需要卸载内容，应在插槽内加 `{#if}`。

Dialog 按窗口独立管理焦点。只有实际进入布局的弹窗才登记；嵌套时先登记外层，后打开的弹窗置顶。仅顶层响应关闭请求。父级拒绝请求不会归还焦点，同轮从 A 切换到 B 不会回到背景，关闭非顶层不抢焦。顶层关闭或卸载后，优先回到下层仍有效的子控件，否则回到下层弹窗。最后一层关闭时仅恢复仍在布局中的原背景控件；原控件已移除则清除焦点。无障碍模态标记由 GPUI 在布局时生成；同帧打开多层时，先布局的弹窗可能也暂时带有标记，窗口结算后刷新为仅顶层。见[弹窗回归](../crates/rui-kit/tests/overlay.rs)。
