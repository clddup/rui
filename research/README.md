# Rui 后端选型：GPUI 与 CPUI

[框架首页](../README.md) · [现有 GPUI 原型](../docs/prototype.md)

**状态：早期调研，未选定默认后端。** Rui 要解决的是如何用 Rust 组件构建原生界面。评估后端的关键在于：同一份组件代码能否可靠地处理输入、保存状态、更新样式，以及应用需要为这些能力付出多少资源成本。

目前 GPUI 已接入 RSX 编译器；CPUI 只做了独立的原生窗口实验。下面的测量不包含 Rui，两组样例也不是可切换的框架后端。

## 先看组件语义

| 问题 | GPUI 0.3.0 | CPUI 0.4.3 |
| --- | --- | --- |
| 视图如何声明？ | `Render` 返回元素，布局和绘制由 GPUI 处理。 | `App::ui` 在当前帧通过 `&mut Ui` 声明控件，CPU 绘制，支持局部重绘。 |
| 点击怎样改变数据？ | 当前原型注册 `cx.listener`，在事件回调中修改模型并调用 `cx.notify()`。 | 按钮在调用处返回交互结果，可根据 `.clicked()` 更新模型。 |
| 怎样区分两个实例？ | 当前原型只给点击元素生成顺序 ID；这不能解决列表重排时的组件身份问题。 | 控件 ID 由父级与位置或显式键产生；仍要定义 Rui 组件自己的身份和状态存储。 |
| 适配难点是什么？ | 代码生成直接使用 `gpui::Context`、`AnyElement` 和样式方法，尚未与后端解耦。 | `&State` 视图不能直接原地修改状态；还要处理一次 UI 声明中不同节点读到不同版本数据的问题。 |

### 最值得先验证的差异

设想同一个窗口在按钮上方和下方各显示一次计数。若在声明按钮时直接修改状态，上方可能读取旧值，下方读取新值。若采用事件回调，就需要明确回调归属、捕获的数据和重绘时机。两种模式的目标相同：**同一次视图更新只展示一个状态版本，一次点击只执行一次操作。**

CPUI 对照原型可以先尝试在声明界面时收集操作，结束后统一修改模型并请求更新。先验证连续点击、重绘和状态一致性，再决定是否值得把这层逻辑做成通用运行时。暂不引入多后端抽象或强制应用使用某种状态库。

## Windows 最小窗口实验

[GPUI 样例](gpui/src/main.rs) 和 [CPUI 样例](cpui/src/main.rs) 各自只显示一行 `Hello, world!`。窗口客户区为 800×600 逻辑像素，125% 缩放下实测均为 1000×750 物理像素。保留各自默认字体，不做像素一致性或绘制速度比较。

环境：Windows 11 x64，Rust 1.100.0 MSVC，Cargo 默认 Release 配置，两个后端均启用各自默认功能。EXE 不包含单独的 PDB；1 MiB = 1,048,576 字节。

| 测量项 | GPUI | CPUI |
| --- | ---: | ---: |
| EXE 字节数 | 12,739,072 | 4,996,608 |
| EXE 体积 | 12.15 MiB | 4.77 MiB |
| 窗口出现 5 秒后，进程工作集 | 53.79 MiB | 21.38 MiB |
| 同一时刻，进程私有提交量 | 68.33 MiB | 3.52 MiB |

内存为最终脚本一次完整运行的快照，不是均值。工作集包含驻留物理内存的共享页；私有提交量包含不一定驻留的私有内存，二者不能相加，也不代表显存占用。早先的三轮试跑在第二轮检测不到 CPUI 主窗口而中断，原因未确认，未纳入表格。

这组数据只能说明当前版本在这个 Windows 最小样例下的差异，不能推断完整应用的资源占用、滚动帧率或耗电。CPUI 官方的性能报告基于 macOS，未混入本表。

### 如何复现

在仓库根目录执行以下 PowerShell 命令。两个样例各有自己的清单和锁文件；`--target-dir` 只共享编译缓存。

```powershell
cargo build --manifest-path research/gpui/Cargo.toml --target-dir target --locked --release
cargo build --manifest-path research/cpui/Cargo.toml --target-dir target --locked --release
./research/measure.ps1
```

[测量脚本](measure.ps1) 默认依次启动并关闭两个样例各一次；加 `-Rounds 3` 可交替顺序运行三轮。测量时保持窗口可见，避免输入和遮挡。首次构建需要下载依赖；运行根项目的 `cargo run --locked` 不会自动构建这些样例。

### 为什么分成两个 Cargo 项目

尝试把两个后端放在同一个清单、通过可选 Feature 选择时，Cargo 在生成统一锁文件时报告版本冲突。`gpui_platform_web 0.3.0` 要求 `unicode-properties =0.1.3`，`cpui-render 0.4.3` 要求 `^0.1.5`。即使当前构建目标是 Windows，锁文件解析也会考虑其他平台依赖。这个问题只针对本次版本组合，不代表未来无法共存。升级任一后端后应重新检查，而不是现在就承诺 Feature 切换。

## 决策前还缺哪些证据

| 验证场景 | 通过标准 |
| --- | --- |
| 用 CPUI 复现[字体实验室](../src/Studio.rsx) | 字号边界、配色轮换、重置和布局一致；记录哪些操作必须暴露后端类型。 |
| 双计数器与可重排列表 | 连续点击不漏发或重复；两个实例互不干扰；重排后状态与焦点仍跟随同一个业务键。 |
| 中文输入与高 DPI | 验证输入法预编辑、候选框位置、选区与复制粘贴，以及跨缩放比例后的光标定位。 |
| 实际负载 | 对相同列表数据、视口和滚动轨迹测量帧时间 p95、CPU 时间、内存和显存，区分冷启动与热启动。 |

**选择原则：** 先满足组件正确性和桌面输入要求，再权衡维护成本与资源消耗。如果一个后端已满足需求，不为多后端本身增加公共 API 的复杂度。

## 依据

- [GPUI 0.3.0 Render](https://docs.rs/gpui/0.3.0/gpui/trait.Render.html) · [Rui 当前代码生成](../compiler.rs) · [窗口和模型入口](../src/main.rs)
- [CPUI 0.4.3 App](https://github.com/DEEIX-AI/cpui/blob/v0.4.3/crates/cpui/src/app.rs) · [控件 ID](https://github.com/DEEIX-AI/cpui/blob/v0.4.3/crates/cpui/src/id.rs) · [官方交互示例](https://github.com/DEEIX-AI/cpui/blob/v0.4.3/crates/cpui/examples/hello.rs) · [官方测量环境](https://github.com/DEEIX-AI/cpui/blob/v0.4.3/docs/zh-CN/performance.md)
