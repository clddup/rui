# .rui → Rust State + QuickJS 访问代理

后续实验：[将 View 局部变量、乘法和条件编译到 QuickJS，自动记录外部 Rust 方法的字段读取](view/README.md)。运行 `cargo run --locked --release --bin rui-view-probe`。下文为第一轮 Cart 代理。

2026-12-23 · experiment/tsx-quickjs · macOS Apple Silicon · Rust 1.100.0。独立验证工程，不修改 Rui 正式编译链。没有 TSX、npm、Node 或开发者手写的 JS 业务逻辑。

## 怎么运行

在本目录运行：

```sh
cargo run --locked --release
cargo run --locked --release -- --verify
cargo run --locked --release -- --verify --schedule
cargo run --locked --release -- --verify --native
cargo run --locked --release -- --bench
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

默认窗口可以直接操作。「增加一本」触发 Rust increment；「重置数量」不改变单价。
--verify 会打开真实窗口，用组件回调和一个工作线程提供的模拟价格完成四次显示检查后退出。--bench 仅测绑定路径，不创建窗口。本地 target 下的证据不纳入 Git。

## 哪些操作真的走了 Rust

- [Cart.rui](src/Cart.rui) 只有普通 Rust State、impl 和 View。[构建脚本](build.rs) 复用 Rui 编译器分析、改写 IR，再生成 GPUI 模板、Rust 访问器和 QuickJS 调度闭包。QuickJS 在运行时执行闭包，不解析 .rui。
- [Proxy](src/proxy.rs) 为每个实例持有一个 Rc<RefCell<State>>，引擎按 UI 线程弱缓存共享。[生成的 JS](target/cart.js) 只持有字段 getter、方法、依赖和操作编号。读取文本时调用 Rust，把结果字符串短暂传给 JS 再传回 Rust，没有常驻业务副本。这不等于零拷贝。Rust 还缓存最后一次显示的字符串。
- 事件经 JS 调用同一对象的 Rust 方法。写入前后比较至多 30 个标量字段，生成变化掩码。后台消息由 UI 线程以 publish 批量写入。**直接改值可被下次读取看见，但若不通知，不会主动刷新。**
- [外部定价函数](src/pricing.rs) 接收普通 &State；测试检查其地址与原始 State 相同。编译器可确定 subtotal 读取数量和单价；total 把整个 self 传给外部函数，只能保守订阅全体字段。单独改变报价更新次数时，total 重算一次但结果不变，只有次数对应的文本收到通知。QuickJS 本身不能观察任意 Rust 字段访问。
- --schedule 仍让 JS 派发动作、选择绑定编号，文本读写只在 Rust。--native 使用同一编译器生成的依赖掩码和相同的变化检测、业务与输出缓存，不初始化 QuickJS；不是另一套原生 GUI，也不是对现有 Rui 全量重渲染的比较。

## 结果

三种模式都在真实窗口通过四步：2 × 25 = ¥50 → 增加一本并优惠 ¥5 = ¥70 → 后台报价改为 28 = ¥79 → 数量重置为 2 = ¥56。五个文本值、求值和变更记录一致。可见性和 GPUI Render 结果逐步核对，不使用离屏渲染。另在默认代理窗口通过 macOS 辅助功能实际触发两个按钮，检查应用日志与截图。只通知变更标签不等同于 GPU 只重绘对应像素。

[初始](target/initial.png) · [加一本](target/proxy.png) · [重置](target/reset.png) · [点击日志](target/clicks.log) · [代理](target/proxy.log) · [仅调度](target/schedule.log) · [Rust](target/native.log)

Release 微基准，每组 12,000 次，三种模式轮换，预热 3 轮、统计 12 轮每次操作耗时的中位数。事件为增加/重置交替，推送为单价 26/25 交替。每次都影响三个绑定，包含方法、字段检测、依赖选择、文字格式化和 Rust 显示缓存更新，不含引擎初始化、后台通信和绘制。

|模式|事件|单价推送|
|---|---:|---:|
|Rust 调度|0.189 µs|0.187 µs|
|QuickJS 仅调度|0.932 µs|0.723 µs|
|QuickJS 完整代理|2.664 µs|2.476 µs|

[基准](src/bench.rs) · [原始 CSV](target/bench.csv) · [测试与 Clippy](target/tests.log)。4 项 Rust 测试覆盖对象身份、漏通知、保守订阅、实例释放及每条 JS 路径 500 轮与 Rust 对照。只比较这份订单的同步绑定，不推算帧率或大列表表现。

## 限制

实验只处理一个静态布局组件、无 View 局部变量、默认初始化、u32/bool 字段、直接字段和无参只读方法文本、无参 State 事件；最多 30 个字段、30 个文本绑定。仅限可信的构建产物。没有实现通用 Rust 反射、复杂对象深层变更、任意表达式、完整错误恢复或 CLI 集成。该子集的依赖在构建时已有保守答案，JS 未增加依赖精度；只有需要执行动态脚本时才值得考虑使用它。
