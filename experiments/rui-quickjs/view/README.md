# .rui View 表达式在 QuickJS 中执行

2026-12-23，macOS Apple Silicon，独立实验。与前一轮 [Cart 代理](../README.md) 的区别：这次单个字段 getter 只返回 Rust 标量，**金额表达式的乘法、局部变量和分支由 QuickJS 真正求值**，不是让 Rust 事先算出每个绑定的文本。原生 GPUI 负责窗口和布局，未使用离屏窗口。

## 一份源码，两条求值路径

[Quote.rui](Quote.rui) 仍然用普通 Rust State。Rui 编译器解析 View 的局部变量和模板，生成原生布局及 [JS 绑定](../target/view/view.js)。没有 .tsx、JS 业务代码、Node 或 JSX 运行时。保留两条显示路径：

- `let subtotal = state.quantity * state.price; let due = if state.flat { state.fixed } else { subtotal };` 编译为惰性局部函数及三元表达式。即使绑定结果不变，每次求值也会替换依赖。选择固定价时只读 flat、fixed；按本时只读 flat、quantity、price。
- `state.total()` 调用 [pricing.rs](pricing.rs) 中相同逻辑。对照模式运行原方法并保守订阅全部字段，不能靠 JS 代理猜测 Rust 内部。默认模式在构建时读取这份明确选入的 .rs 源码，为支持的纯表达式生成带读取记录的 Rust 方法体，返回金额和这次读取过的字段集合。调用方仍然写普通字段，不需要手写 Signal。不能等价改写的方法回退到原方法和全部字段。见 [编译转换](compiler.rs)、[生成的 Rust](../target/view/view.rs)。

两条路径共享同一份 Rust State。写入通过事件或 publish 提交，按变更字段通知；不是拦截所有外部写入。JS 只保存订阅信息和闭包，没有复制常驻业务状态。普通字段经过桥接时仍有调用和数值转换成本。

## 可见窗口验证

Release 模式两个窗口分别运行，先增加当前未使用的固定价，再切到固定价、提高单价、更新无关的同步次数、切回按本、再提高单价。每步检查可见性、GPUI Render 的七个文本结果和金额依赖。两个金额均为 50 → 50 → 81 → 81 → 81 → 52 → 54。含首次显示，JS 表达式和记录读取的 Rust 方法均求值 4 次；原始 Rust 方法保守求值 7 次。这里数的是计算次数，不是屏幕重画次数。

[追踪截图](../target/view/tracked.png) · [普通截图](../target/view/opaque.png) · [追踪日志](../target/view/tracked.log) · [普通日志](../target/view/opaque.log)

## 正确性与成本

- 固定随机序列提交 10,000 次更新（包含相同值）。两种模式每步与原始 Rust View 计算的所有显示值一致。含初始化，金额表达式求值 5,804 次；记录 Rust 读取后也是 5,804 次；未记录的对照为 9,914 次。还验证了切换分支但金额相同、多字段合批、无变化、共享引擎多实例隔离。
- 首轮发现 2,479,403,867 跨桥变成负数，已在本实验将字段和方法返回值以可精确表示 u32 的 f64 传给 QuickJS；新增 i32 边界至 u32::MAX 用例。[初次失败](../target/view/initial-u32.log) · [修复后的测试](../target/view/tests.log)
- Release 单进程，两种模式交替，预热 3 轮、统计 12 轮，每轮每种模式 12,000 次单字段推送（单价、固定价、同步次数、模式轮换）。两个金额绑定同时运行。普通模式每次推送中位耗时 3.180 µs，记录读取后 2.576 µs，降低约 19%。这是相同输入减少多余计算的收益，**不是**相对纯 Rust 的收益；不含引擎启动及绘制，不代表 FPS。[原始 CSV](../target/view/bench.csv) · [汇总](../target/view/results.txt)

## 范围与复测

仅验证静态树的动态文本、纯 let、u32 乘法、bool 条件、字符串字面量、无参事件和指定 pricing.rs 的纯方法。局部变量按需计算，不能一般化到含副作用、溢出或 panic 的初始化。乘法采用 32 位无符号回绕，不模拟 Rust Debug 溢出异常。没有自动扫描任意 crate、宏、异步或第三方二进制依赖。保守订阅只覆盖本 State，不覆盖未通知的全局状态。

在上一级 rui-quickjs 目录执行：

```sh
cargo test --locked -- --nocapture
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --release --bin rui-view-probe
cargo run --locked --release --bin rui-view-probe -- --verify
cargo run --locked --release --bin rui-view-probe -- --verify --opaque
cargo run --locked --release --bin rui-view-probe -- --bench
```

本机 target/view 内为本轮证据快照，不随源码分发。
