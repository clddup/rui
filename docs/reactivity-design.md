# 更新设计：把状态提交、业务计算和视图复用分开

**决策范围（2026-12-24）**：已接入 0.4.0 开发版的编译器和运行时，不是已发布版本。见[可运行写法](components.md#投影视图与重组件复用)。

## 一个默认路径，一个可选契约

普通组件继续用 Rust `State`、`state.status` 和 `State::save`。不要求每个字段变成 Signal，不把所有数据转成 Store，也不为了判断界面是否该刷新而执行任意 Rust 方法。事件和有效异步回调结束时统一提交。已有固定文字优化只在它已证明安全的范围内生效，不作为处理复杂组件的必要条件。

对有大量无关写入的组件，增加一个可选的纯函数。它把本地状态转换为模板**唯一能读取的本地输入**。结果必须拥有数据、可比较、不可在背后变更，通常为小型 `#[derive(PartialEq)]` 结构体。普通字段、元组也可以。模板拿到的是 `&Screen`，变量名为 `view`，不是同时再给一份 `&State`。原始状态由实例持有，事件继续绑定原始方法。

```rust
#[derive(PartialEq)]
struct Screen {
    total: u64,
    disabled: bool,
}

#[rui::project]
fn screen(s: &State) -> Screen {
    Screen { total: u64::from(s.quantity) * 25, disabled: s.pending }
}
```

```jsx
<div class="flex flex-col">
    <text>"合计："{view.total}</text>
    <button disabled={view.disabled} onClick={State::add}>增加</button>
</div>
```

这不是把最终文字拿来比较。列表顺序、行键、交互状态、命令、无障碍信息以及回调捕获的业务 ID 都是输入。模板漏写输入字段时，访问不存在的 `view.xxx` 应由 rustc 拒绝。不能用忽略行为字段的自定义相等性，不能把指向同一可变对象的两个句柄当成前后快照。

## 提交规则

1. 初次挂载按组件实例求值并保存一份输入。同步处理与有效异步回调共用现有实例提交点，先按原语义启动任务。相等只能省通知，不能吞掉任务、命令或回调。
2. 每次正常提交计算最新输入并替换旧输入。不同才通知该实例；相同不通知。显式 `Update::Unchanged` 仍优先，丢弃旧缓存，下一次完整渲染从真实状态读取。异常展开不能保留半更新的缓存。
3. Props、Context、共享 Store、主题和窗口刷新保持独立路径。投影内不读 Store、Context、时钟、数据库或其他隐式依赖。运行时拦截了常见 Store 和 Context 访问，但 Rust 类型系统不能证明任意函数纯净。外部变化通过原有任务或 Store 送入 UI。
4. 昂贵计算才用按实例存放的单项 `Memo<K,V>`，输入是纯函数的完整实参，不是让开发者维护一份平行依赖表。例如 `memo.get((price, quantity))` 对应 `fn(&(u64, u32)) -> u64`。同键复用，不同键重算；分支先选输入再调用。普通 `&State` 黑盒即使跨十个文件也可在投影里求值，但每次提交都要运行，不能宣称自动发现其内部依赖。大集合不要每次复制或逐项比较，按数据源身份和可靠修订号组织缓存。修订号不可靠时不缓存。
5. 组件输入不同不等于所有子树都应重建，也不等于可以任意跳过布局。普通动态内容仍走 GPUI 布局；不保存一次性元素或插槽。已知外部尺寸的重组件继续使用原生保留视图，独立比较数据、样式和布局，更新最新回调，辅助功能开启时退出绘制缓存。大列表采用虚拟化与稳定键，普通 `#each` 不承诺自动虚拟化。

## 普通构建中的文字值复用

整组件不能安全地只刷新文字时，仍可单独复用文字的**值**。例如 [Workbench](../examples/workbench/src/Workbench.rui) 的最近一次交互和 [FileDesk](../examples/workbench/src/FileDesk.rui) 的文件名，直接写 `<text>{state.last}</text>`，不需要先 `.clone()`。在五个应用的十个有状态模板中，这两处各生成一个 `text-values` 位置；独立文字视图仍为 **0/10**。两项不是同一口径，不能相加当作免重建比例。

[编译器](../crates/rui-compiler/src/emit/values.rs)只选取直接读取的 `String` 字段，不穿透方法、循环、条件或可能遮蔽 `state` 的绑定。[运行时](../crates/rui/src/bindings.rs)核验具体类型；同名自定义类型仍走原表达式的 `.to_string()`。短于 24 字节时直接借用内容构造 GPUI 文字值，不为其申请缓存；长串按实例和位置惰性保存上一次 `SharedString`，按内容比较，改短时释放旧长串。正常通知、局部计算、样式、布局、子组件和事件捕获照常执行，不复用元素。设置 `compiler.automatic_bindings(false)` 同时关闭独立视图与值复用。

本机 Apple Silicon 的 Release 文字转换微基准，7 组、每组 20 万次取中位数。普通路径已去掉示例中的冗余 `.clone()`，对照的是 `.to_string().into()`。短文件名 40.54 → 18.42 ns/值，同内容长提示 41.86 → 20.35 ns/值，交替变更的长提示 45.05 → 44.12 ns/值。最后一项未观察到明显收益。这里不计组件构建、布局和绘制，不能换算成应用帧率。

```sh
cargo rui check --explain -p rui-workbench
cargo test --locked -p rui-consumer-tests --features binding-probe --test bindings
cargo test --locked --release -p rui --lib text_value_cost -- --ignored --nocapture
```

## 为什么不把响应式库作为前置条件

同一动态组件的实窗试验中，12 次无关写入，分字段 Floem、Reactive Graph 或 Reactive Stores 都能让派生求值降到 0；未改变通知策略时，父组件仍构建 12–13 次。整个模型放在单个信号中则仍求值 12 次。依赖图可以省计算，不能决定 GPUI 的组件失效边界。普通 derive 也无法改写任意其他文件里的字段访问。因此不引入强制的第二套调度器。

## 实现与验收

- [编译器契约](../crates/rui-compiler/src/hooks.rs)校验属性、签名、尺寸和冲突；[模板检查](../crates/rui-compiler/src/validate.rs)拒绝投影模板直接依赖原始 State，拒绝保留视图消费一次性插槽。
- [实例提交](../crates/rui/src/task.rs)在普通更新、[投影](../crates/rui/src/projection.rs)和自动文字绑定之间选择一个路径，不给所有组件同时创建三套缓存。投影与 Props、Context、Store 的更新相互独立。
- [保留视图](../crates/rui/src/retained.rs)持有独立的 Store 订阅、组件路径和交互状态。Props 不等就用本帧新输入重建；相等才允许 GPUI 尝试复用。不能隐藏上层布局或自身订阅变化。不要把可变对象藏在等价的 Props 中。
- 同一子树只允许一层绘制回放。GPUI 0.3 回放父视图时更新父级的绘制区间，但内层缓存记录的索引仍可能指向旧位置。在模板保留边界内，`Scope::retained` 仍同步输入，自动文本仍按依赖计算，但二者不再独立回放。边界外行为不变。第三方直接调用 GPUI `Entity::cached` 不受此保护，应使用 [Scope::retained](../crates/rui/src/runtime.rs) 或移出保留边界。
- [工作台](../examples/workbench/src/DataDesk.rui)展示投影如何覆盖排序、选中、编辑、弹窗；[Notes](../examples/notes/src/Notes.rui)将搜索输入与选中项分离，不为切换选择重复筛选。大集合按稳定键使用 [Rows 增量替换](data.md)；改动排序字段需要显式重新排序。
- [消费者测试](../tests/consumer/src/projection/tests.rs)覆盖同值换目标、异步取消与替换、卸载和重挂、独立订阅、Context、读屏和本地事件。[可见窗口对照](performance.md#复杂组件与增量更新)分别统计求值、构建、绘制与内存。没有净收益证据的场景不默认开启。
