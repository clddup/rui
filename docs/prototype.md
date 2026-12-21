# 运行 Rui 的 GPUI 验证原型

[返回框架首页](../README.md) · [GPUI 与 CPUI 选型研究](../research/README.md)

这里记录的是当前 RSX → GPUI 实现的行为，不是 Rui 的最终后端选择。根项目没有切换到 CPUI 的 Cargo Feature；两种后端的最小窗口对照实验独立于本示例。

字体实验室是验证 Rui 组件模型的示例应用，不是框架的安装模板。示例使用 GPUI 0.3，已在 Windows 11 x64、Rust 1.100.0 MSVC 和 Visual Studio C++ 构建工具环境验证。其他平台尚未验证。

![字体实验室原生窗口](studio.png)

## 运行和测试

在仓库根目录执行：

```sh
cargo run --locked
cargo test --locked
cargo build --release --locked
```

首次构建需要下载并编译 GPUI 及其依赖。窗口打开后，点 `−` / `+` 可在 16–72 px 之间调整字号；点「切换配色」轮换四组前景色和背景色；点「重置」恢复 48 px 和第一组配色。修改 `.rsx` 后重新执行 `cargo run --locked`，目前没有热更新。

## 源码与编译过程

[build.rs](../build.rs) 扫描 `src` 直属的 `.rsx` 文件，以文件名的小写形式生成独立 Rust 模块。[编译器](../compiler.rs) 解析视图，生成 GPUI 调用并写入 Cargo 的 `OUT_DIR`。[窗口入口](../src/main.rs) 引入生成模块，用 GPUI 的 `Render` 实现连接根模型和视图。生成文件不要手改或提交。

[Studio.rsx](../src/Studio.rsx) 包含根模型、事件、视图和状态测试。它用 `use crate::brand::Brand;` 导入 [Brand.rsx](../src/Brand.rsx)，用 `use crate::theme::PALETTES;` 导入[普通 Rust 模块](../src/theme.rs)。解析和代码生成测试见 [tests/rsx.rs](../tests/rsx.rs)。

首页的计数器是视图示例，不包含独立窗口入口。若要用它替换当前示例，可把代码放入 `src/Counter.rsx`，在 `src/main.rs` 中改用 `counter::Counter` 作为根模型，并在其 `Render` 实现中调用 `counter::counter(self, cx)`。仅在已有视图中嵌入 `<Counter />` 还不能创建独立的有状态实例。

## 当前语法边界

| 能力 | 支持范围 |
| --- | --- |
| 文件与模块 | 顶层普通 Rust 项、`use`、`pub`、别名与分组导入。暂不递归扫描子目录。 |
| 视图 | 顶层 `fn … -> View`，接收一个模型引用或无参数。函数体支持 `let` 语句和一个 JSX 根元素，不支持在任意 Rust 表达式里嵌套 JSX。 |
| 元素与组件 | `div`、`text`、`button` 和 `<Brand />` 形式的无状态子组件。子组件暂不接收参数和子内容。 |
| 事件 | `onClick={Studio::larger}` 绑定模型方法，编译器补上点击标识和重绘通知。无状态组件暂不能绑定点击事件。 |
| 样式 | 支持部分静态工具类与混合数组。动态字符串仅识别 `bg-[#RRGGBB]` 和 `text-[#RRGGBB]`。未知静态类编译报错，未知动态类被跳过。 |
| 内联属性 | `width`、`height`、`border_radius` 和 `font_size` 接受 Rust 数值表达式，单位为逻辑像素，优先于 class。 |
