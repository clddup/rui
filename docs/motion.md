# Rui 动画

动画描述的是同一个节点如何从旧值到达新值。Rui 只在目标改变后插值，第一次渲染直接放到目标位置。首次出现就要播放动画，用 `animate-*`；离开时还要保留内容，用 `{#presence}`。

## 一个可以直接使用的组件

保存为 `MotionDemo.rui`。不用引入 CSS、定时器或 GPUI 类型。

```rust
#[derive(Default)]
struct State { open: bool }

impl State {
    fn toggle(&mut self) { self.open = !self.open; }
}

fn MotionDemo() -> View {
    return (
        <div class="flex flex-col p-4 gap-3">
            <button label="切换详情" onClick={State::toggle}
                class="flex items-center justify-center w-[100px] h-[32px] rounded-md text-[#ffffff] bg-[#343442] hover:bg-[#6345dc] transition-colors duration-160">
                切换详情
            </button>
            <div class="size-[18px] rounded-full bg-[#6345dc] transition-transform spring-smooth"
                style={{ translate_x: if state.open { 82 } else { 0 } }}/>
            {#presence fade = state.open}
                <text style={{ opacity: fade.progress, translate_y: 8. * (1. - fade.progress) }}>详情</text>
            {/presence}
        </div>
    );
}
```

运行 `cargo run --locked -p rui-tint`，点击「下一组」可观察[色笺的自定义贝塞尔过渡](../examples/tint/src/Palette.rui)。[消费者模板](../tests/consumer/src/Motion.rui)和[绘制测试](../tests/consumer/src/motion.rs)还覆盖带键列表、第三方标签、分步延迟、快速反向、退出和减少动态效果。

## 过渡与预设

| 写法 | 语义 |
| --- | --- |
| `transition-colors` | 显式背景、文字和边框纯色。用预乘 alpha 的 sRGB 分量插值。不猜测继承文本色、缺省背景或渐变的端点。 |
| `transition-opacity` | `opacity-50` 表示 50%；`style={{ opacity: 0.5 }}` 取 0 到 1，默认 1。 |
| `transition-transform` | 只支持平移。`translate-x-[-8px]`、`translate-y-[12px]` 或内联 `translate_x`、`translate_y`，有符号逻辑像素。布局占位不动，子树绘制与命中一起偏移，仍受父容器裁剪。 |
| `transition` / `transition-all` / `transition-none` | 前两者是以上三组的并集，不含尺寸或任意 CSS 属性。最后一个关掉过渡，不关闭独立预设。 |
| `duration-200 delay-75` | 非负整数毫秒。定时过渡默认 150ms、无延迟、`ease-out`。0ms 过渡立即到达。 |
| `ease-linear`、`ease`、`ease-in`、`ease-out`、`ease-in-out` | GPUI 基础库的线性和标准缓动。 |
| `ease-[cubic-bezier(0.22,1,0.36,1)]` | 四个有限十进制数。两个 x 取 0 到 1，y 可越界；颜色、透明度会限幅。参数间不写空格。 |
| `ease-[steps(4,end)]` | 正整数。位置默认 `end`，也支持 `start`、`jump-start`、`jump-end`、`jump-both`、`jump-none`（至少两步）。正延迟期间不提前跳动；定时过渡在延迟后的首个正进度帧起跳。 |
| `spring-smooth` | 配合过渡目标，让位移和透明度改用弹簧，反向保留速度。阻尼比 0.85，`duration-*` 是响应参数，默认 280ms，不是总时长。弹簧不使用 delay/ease，颜色仍走定时过渡。 |
| `animate-fade-in`、`animate-slide-up` | 一次性淡入（180ms）、从下方 12px 淡入（240ms）。 |
| `animate-pulse`、`animate-bounce` | 循环呼吸（1600ms，透明度系数 1 → 0.45 → 1）、上跳（800ms，上移 8px 后返回）。默认逐段 `ease-in-out`。`animate-none` 关闭预设。 |

同类设置后写覆盖前写；例如 `transition-colors transition-opacity` 只过渡透明度。先按原顺序合并工具类、原生样式，再应用内联目标。多个声明不会在一帧内反复重定向同一属性。预设共用时长、延迟、曲线，透明度乘在过渡值上，偏移加在过渡值上。若需要彼此独立的时长，可分到父子节点或使用原生接口。

内置 `button` 能对 `hover:` 的显式颜色和透明度做过渡；没有明确起点的颜色仍即时变化。动画悬停并入基础样式，键盘焦点和按下反馈仍由 GPUI 即时覆盖；未参与动画的悬停沿用原优先级。禁用时不再以悬停为目标，禁用样式和点击保护立即生效。使用原生 utility 的按钮继续由该 utility 管理交互，不能再混用内置状态类。`input` 和 `textarea` 只处理外框节点，不替换编辑器的内部动画。

普通悬停用 GPUI 的 `hover`。需要插值时，Rui 在指针进出且按钮可用时通知所属 GPUI 视图，不要求整个窗口刷新。禁用期间只记录指针是否在按钮内，重新启用时无需移动鼠标即可恢复正确目标。所属视图可能是根视图，并不保证只有按钮本身重新构造。见[消费者交互测试](../tests/consumer/src/motion.rs)。

静态 class 编译成类型化声明；别名、动态 class、live 和补全共用相同的工具类校验。非法静态类阻止编译；动态非法值报告位置并跳过。内联值是 Rust 表达式，取值范围在运行时检查。状态按窗口、组件路径、循环业务键、局部站点和动画通道隔离；同一预设重绘不重播，切换预设或卸载后再挂载会重新开始。响应系统减少动态效果，过渡、弹簧和出入场直接到目标，循环停在静止姿态。

## 延迟卸载，而不是缓存上一帧

```rust
{#presence fade = state.open, rui::motion::Transition::new(std::time::Duration::from_millis(240))}
    <button label="保存" disabled={!state.open} onClick={State::save}
        style={{ opacity: fade.progress.clamp(0., 1.) }}>保存</button>
{/presence}
```

省略逗号及策略时默认 180ms `ease-out`。块内变量是 `PresenceSample`，提供 `phase`、`status`、`progress`。编译器在父组件每次渲染时采样；进入、显示、退出阶段才构造块内节点。退出途中重新显示会从当前进度反转。不要再用同一条件的 `{#if}` 包住它，也不要在退出前删除列表行或清空块内读取的数据。块外已构造的插槽不受这个分支控制。

**退出中仍然是活的子树**，不会自动屏蔽整棵树的鼠标、焦点、快捷键和辅助功能。按需要禁用控件、转移焦点，或立即卸载交互部分，只给装饰内容播放退出效果。退出完成后块内节点不再生成。自定义曲线允许过冲，绑定透明度前请限幅。

## 第三方库与自定义关键帧

原生控件用 `let (node, presentation) = props.style.apply_in(scope, 0, div());`，安装子节点及交互后返回 `presentation.wrap(node)`。旧 `apply` 仅应用静态样式，遇到动效声明会提示迁移。参见[独立组件库](../tests/widget-lib/src/lib.rs)。

`rui::motion` 再导出已有 GPUI 基础库的 `Keyframe`、`Keyframes`、`Timing`、`Easing`、`Transition`、`Spring`、`Presence` 及采样器。下面的原生控件片段播放自定义透明度序列：

```rust
use rui::motion::{Keyframe, Keyframes, Timing, animate_keyframes};
use std::time::Duration;
let frames = Keyframes::try_new([
    Keyframe::new(0., 1.0_f32),
    Keyframe::new(0.3, 0.5),
    Keyframe::new(1., 1.),
]).unwrap();
let id = scope.motion_id(1);
let alpha = scope.with_context(|window, cx| {
    animate_keyframes(id, &frames, Timing::new(Duration::from_millis(400)), window, cx).value
});
```

不同通道用不同的稳定站点，不按标签、列表下标、每次变化的目标值生成 ID。显式重播才将播放代次放入身份。不要跨帧缓存元素或 Scope。

## 动画结束后的帧请求

有限动画结束后不应继续请求下一帧。循环动效要由调用方移除，或用 `animate-none` 停止；上一帧已经排队的回调仍可能执行一次。[消费者回归](../tests/consumer/src/motion.rs)只在改变目标时刷新，然后按 20 ms 的模拟时钟派发 GPUI 已请求的回调，不强制绘制。分别检查进场、退场及停止 Pulse 后连续 50 个时钟步没有回调、没有新增模板构建。这验证的是调度，不是实际显示器的帧数或功耗。

## 为什么没有换成 Lightning CSS

`lightningcss 1.0.0-alpha.72` 关闭默认特性后可以读取标准 CSS transition、animation 和 @keyframes，但它不解释 Rui 的工具类。独立探针从 Live 和 EmptyState 取 13 个工具类词次：声明解析器拒绝 11 个，另两个 `hover:` 被识别为自定义属性。负时长、越界贝塞尔和 `steps(0)` 仍需额外检查。该探针的 Lightning CSS 常规及构建传递依赖共 51 个，默认 `rui-style` 为 0；不是最终应用的体积或性能对比。因此保留共享类型化解析器，未引入新依赖。若以后支持整张 CSS 样式表，可考虑只在构建期将受支持子集降为 Rui 声明。本版不是 CSS 引擎，不提供样式表、任意旋转缩放或 CSS `@keyframes` 语法。
