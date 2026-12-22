# Rui Kit 组件索引

[框架接入](../README.md) · [核心标签](components.md#内置控件) · [自己封装组件库](architecture.md#自己封装库)

在应用普通依赖中增加 `rui-kit = { path = "../rui/crates/rui-kit" }`。从 `rui_kit` 根模块导入组件，不需注册额外标签、主题或事件。下面是一个可作为根组件的受控表单：

```jsx
<script>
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
</script>

<Panel>
    <Switch label="自动同步" checked={state.sync} onChange={State::sync}/>
    <FormField label="网络" hint="开启同步后可修改">
        <Checkbox label="仅使用 Wi-Fi" checked={state.wifi_only} disabled={!state.sync} onChange={State::wifi_only}/>
    </FormField>
</Panel>
```

## 公开组件

下列是组件库的完整清单，未把核心标签、枚举、样式变体或子零件计入组件。带有[默认值](components.md#组件属性默认值)的属性可以省略。比如 `<Button label="保存" onClick={State::save}/>` 即可使用中等尺寸的普通按钮。需要时再增加 `variant={ButtonVariant::Primary}` 或 `loading={state.saving}`。无须传入一串 `false`。

| 类别 | 组件 | 属性与行为 |
| --- | --- | --- |
| 动作 | [Button](../crates/rui-kit/src/actions/Button.rui) | 必填 `label`、`onClick`。可选 `variant`、`size`、`disabled`、`outline`、`loading`。`ButtonVariant` 有 `Default`、`Primary`、`Secondary`、`Danger`、`Quiet`、`Ghost`、`Link`、`Text`；`ButtonSize` 有 `XSmall`、`Small`、`Medium`、`Large`。旧名 `Variant` 仍可用。 |
| 表单 | [TextField](../crates/rui-kit/src/forms/TextField.rui) | 必填 `value`、`onInput(String)`；可选 `label`、`placeholder`、`onSubmit`、`size`、`invalid`、`readonly`、`disabled`。`label` 优先于占位文字作为辅助名称。 |
| 表单 | [FormField](../crates/rui-kit/src/forms/FormField.rui) | `label` 和控件插槽必填，`hint`、`error: Option<String>` 可选。错误优先于提示。只负责展示，不执行校验或自动关联辅助技术标签。 |
| 表单 | [Checkbox](../crates/rui-kit/src/forms/checkbox.rs) | `label`、`checked`、`onChange(bool)` 和可选 `disabled`。`indeterminate={true}` 优先显示半选；此时激活请求 `true`，是否接受由父级决定。 |
| 表单 | [Switch](../crates/rui-kit/src/forms/switch.rs) | `label`、`checked`、`onChange(bool)` 和可选 `disabled`；面向即时开关设置，保留独立的 Switch 语义。 |
| 表单 | [RadioGroup](../crates/rui-kit/src/forms/radio_group.rs) | 垂直单选组，`label`、`items`、`value`、`onChange(String)`。方向键移动并选择。 |
| 导航 | [Tabs](../crates/rui-kit/src/navigation/tabs.rs) | 水平页签栏，参数同单选组。左右键移动焦点，Enter 或空格激活；内容区域与挂载策略由父组件管理。 |
| 布局 | [Panel](../crates/rui-kit/src/layout/Panel.rui) | 由 `panel` 与 `radius_lg` 控制背景和圆角，内容插槽必填，支持可选 `header` 和 `footer` [命名插槽](components.md#命名插槽)。 |
| 反馈 | [Progress](../crates/rui-kit/src/feedback/progress.rs) | `label` 和 `value: f32`，数值为百分比，限制在 0–100，NaN 按零处理。 |
| 反馈 | [EmptyState](../crates/rui-kit/src/feedback/EmptyState.rui) | 必填 `title`，可选 `description` 和操作插槽。典型用法是搜索或列表为空时提供创建、重试操作。 |
| 表单 | [TextArea](../crates/rui-kit/src/forms/TextArea.rui) | 与 `TextField` 相同的受控接口，以 `height: f32` 替代 `size`，默认 120、最小 40。Enter 换行，⌘Enter 或 Ctrl+Enter 提交。 |
| 选择 | [Select](../crates/rui-kit/src/overlay/select.rs) | `label`、`items: Vec<Choice>`、`value`、`onChange(String)` 和可选 `disabled`。高亮与已选值独立，方向键跳过禁用项，确认才发事件。 |
| 弹窗 | [Dialog](../crates/rui-kit/src/overlay/dialog.rs) | `open`、`title`、`onDismiss` 和内容插槽。Esc 和遮罩只请求关闭；父级接受关闭时恢复焦点。 |
| 数据 | [VirtualList](data.md) | `rows: Rows`、`value`、`onChange(String)`，可选 `height`。等高文本行，按业务键选中。 |
| 数据 | [Table](data.md) | 同 VirtualList，另需 `headers: Vec<String>`，固定表头，虚拟化等宽文本列，可选 `sort` 与 `onSort` 实现受控排序。 |
| 资源 | [Icon](../crates/rui-kit/src/icon.rs) | `path` 为应用注册的 SVG 名称；可选 `size`（默认 16）、`color`（默认主题 ink）、`label`（空值表示装饰）。 |

### 控件尺寸和状态

`Button` 和 `TextField` 共用 `ControlSize`（也可写 `ButtonSize`），从小到大为 20、24、32、36 逻辑像素，默认 Medium。按钮的 `Link` 和 `Text` 是视觉变体，不自动打开链接。`loading` 保持原来的文字占位和辅助名称，显示三点动画。加载和禁用均阻止激活，保留 1px 的 `edge` 边框；实心按钮使用 `disabled_surface`，描边按钮背景透明。两种状态都不再应用普通悬停色。

`TextField` 的 `invalid` 仅表示错误外观，错误说明由 `FormField` 提供。只读、禁用和输入法切换遵循[核心输入协议](components.md#受控输入条件与列表)。`onSubmit` 可传方法或转发可选回调。输入框的 `input_border`、`ring_color` 和 `surface` 与面板独立。`radius` 和 `radius_lg` 为逻辑像素，非有限值、负数按零处理。

## 主题和工作台

在源码根目录运行 `cargo +1.100.0 run --locked -p rui-workbench`。工作台是普通应用，其[主模板](../examples/workbench/src/Workbench.rui)展示自定义主题、按键切换、嵌套对照和事件反馈。在「主题对照」中，左侧主题色同时作用于两块预览，各自使用该色的浅色版和深色版。右上角深色模式只改变工作台外层。任务达到 100% 时增加按钮保持禁用色；进度条和开启的开关仍显示所选强调色。[测试](../examples/workbench/src/tests.rs)直接核对每块面板内的 GPUI 绘制结果。

在脚本导入 `rui_kit::{Theme, Panel}` 后，以下模板只为第一个面板覆盖配色。使用 `Theme::light()`、`Theme::dark()` 或自定义 `Theme { accent: 0x087762, accent_hover: 0x065f50, ..Theme::light() }`。默认采用 GPUI Kit 风格的 neutral/shadcn 浅色桌面 token，支持 `radius`、`radius_lg`、`panel`、`input_border`、`switch`、`switch_thumb`、`tab_*` 等可扩展字段。颜色是 0xRRGGBB；改变强调色时一并检查悬停、禁用和前景色的对比度。

```jsx
<div class="flex flex-col gap-4">
    {#provide Theme::dark()}
        <Panel><text>局部深色</text></Panel>
    {/provide}
    <Panel><text>外层配色</text></Panel>
</div>
```

把提供块放在根容器的第一层，包住应用内容即可统一设置。业务布局可用 `Theme::current()` 读取相同色值；已有显式颜色、系统菜单和底层编辑器内部绘制不自动替换。切换主题不会重建输入实例。[渲染上下文](components.md#渲染上下文)也可用于组件库以外的自定义类型。

## 受控选择与焦点

`onChange` 只是请求，父组件决定是否接受；重绘读取父组件给出的 `checked` 或 `value`。禁用的选择控件不发送事件，左键点击也不应激活外层可点击容器。

下拉框、单选组和页签共用 [Choice](../crates/rui-kit/src/choice.rs)。`items` 接收 `Vec<Choice>`，例如 `vec![Choice::new("local", "本地"), Choice::new("remote", "远程").disabled(true)]`。`value` 和回调载荷使用稳定的 `String` ID，不使用位置或显示文本。不同组可以复用 ID；同一组重复 ID 会显示诊断，不挂载有歧义的选项。未命中时不自动选第一项。Tab 在组之间移动，方向键跳过禁用项；重新激活已选项不触发变更。

参考[多控件消费方](../tests/consumer/src/Preferences.rui)、[交互回归](../tests/consumer/src/kit.rs)、[绘制验证](../crates/rui-kit/tests/progress.rs)和[片段库表单](../examples/notes/src/Notes.rui)。这些测试不能代替系统读屏和真实输入法验收。

## 扩展约定

- **公共 API 与目录分开。** [入口](../crates/rui-kit/src/lib.rs)只导出支持的组件和类型。按使用职责将模板与原生实现放在同一区域，简单组件单文件；出现成套子控件、独立状态或多个专属模块时再拆组件子目录。不为每个控件创建空的 styles、hooks 或 types。
- **先组合，缺交互能力再适配原生。** 用模板组合插槽和现有标签；需要焦点组、控件角色、方向键协议等时，适配同版本 gpui-base 的无样式原语。两种实现向应用暴露相同的 `Props + render` 协议，通用编译器不认识这些组件名。
- **默认视觉与可配置属性分开。** [主题](../crates/rui-kit/src/theme.rs)提供 GPUI Kit 风格的中性桌面 token，并额外提供圆角、面板、输入边框、Switch、Tab 和焦点环字段；[选择协议](../crates/rui-kit/src/choice.rs)管理组内身份和交互约束。Button 暴露 `variant`、`size`、`outline`、`loading` 等模板属性，组件默认绘制遵循 GPUI Kit 的 32px 中等控件、6px 圆角和状态色，但应用可覆盖所有主题 token。
- **新增交互组件必须验证实际消费。** 用普通 `.rui` 父组件验证载荷、重绘、禁用和键盘操作；列表型控件还需检查重排、重复键和焦点。不把只生成了模板或只有外观的组件列为已支持。

## 弹窗和数据联动

[数据工作页](../examples/workbench/src/DataDesk.rui) 展示共享 `Rows`、下拉切换数据量、按列排序、受控选择、弹窗编辑和 SVG 图标。切换选中项时只克隆 `Rows` 句柄，不逐行重新创建。让 Dialog 持续挂载、只修改 `open`；父级决定接受还是拒绝 `onDismiss`。在弹窗内部使用 Select 时，第一次 Esc 先收起下拉框，第二次才请求关闭弹窗。插槽仍由声明方构建，若隐藏时需要卸载内容，应在插槽内加 `{#if}`。
