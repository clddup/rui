# 05 · 无 `build.rs` 的 `components!()` 探针

**结论：不切换。** 稳定 Rust 1.100.0 上，只增加 `.rui` 或 SVG 时，三种 Cargo 命令都可能成功却继续使用旧清单。保留脚手架生成的最小 `build.rs` 和 `rui_build::build()`；[现有流水线](../crates/rui-build/src/lib.rs) 用 `cargo:rerun-if-changed=src` 追踪目录。普通用户不用编辑脚本，不等于能安全删除脚本。这次不改生产宏，也不据此裁撤 `build_with`。

## 实测方法与结果

2026-12-23，macOS 27.0.1，`aarch64-apple-darwin`，rustc 1.100.0 (`0ef1bc386`)、Cargo 1.100.0 (`3acc79c0c`)、proc-macro2 1.0.107（`span-locations`）。仓库外 `mktemp -d`，独立 Cargo 包，离线、无 GUI。宏递归扫描调用包 `src`，排序，调用本地 `rui-compiler` 的 `analyze`、`check_name`、`generate`，按绝对路径为已发现文件展开 `include_str!` / `include_bytes!`。宏依赖树无 GPUI。

两个清单样例各用空 target 冷启动（一个空目录，一个预置文件）。只打印嵌入路径和内容，不链接 UI。每步只变更模板或 SVG，不改 `.rs`、清单，不 `cargo clean`，不启动监听器。逐次执行以下命令，核对 `Fresh` / `Dirty` 和两份二进制输出是否与磁盘一致：

```sh
cargo +1.100.0 check --offline -v
cargo +1.100.0 run --offline -v
cargo +1.100.0 build --release --offline -v
./target/release/inventory-probe
```

| 操作（两类文件分别变更） | 三种命令的结果 |
| --- | --- |
| 空的 `src/views/sub`、`src/assets/icons` 首次加入 `First.rui`、`first.svg` | 均 `Fresh`，输出仍空。另以 SVG 单独首增复核 `run`，同样漏检 |
| 预置 `Card.rui`、`a.svg` 后分别修改内容 | 均 `Dirty`，`has changed`，输出更新 |
| 在两处各建 `deeper/`，加入 `More.rui`、`b.svg` | 均 `Fresh`，仍只有两项；再改已知 `a.svg` 才一次变成四项 |
| 将已知文件改名为 `Renamed.rui`（同步函数名）、`renamed.svg`，再逐个删除 | 均 `Dirty`，旧路径 `is missing`，清单正确；这不证明能发现纯新增 |
| 删掉最后两项，再按原路径恢复 | 删除重建至空，恢复均 `Fresh`，仍空 |

单独编译过程宏 `cargo +1.100.0 check --offline`：`proc_macro::tracked::path("src")` 报 E0658（`proc_macro_tracked_path`，#99515），旧拼法 `proc_macro::tracked_path::path` 报 E0433。直接 `include_str!` / `include_bytes!` 目录均报 `Is a directory`。空目录样例 `.d` 中没有供后续新增触发的目录依赖。

## 最小复现

在仓库根运行。缩减为单层目录，只编译发现的模板并展开清单；不需要运行时。实测输出 **0 → 0**，第二次显示 `Fresh app`，正确结果应为 **0 → 1**。

```sh
repo=$PWD
cd "$(mktemp -d)"
cargo +1.100.0 new --offline --vcs none --lib scan
cargo +1.100.0 new --offline --vcs none app
printf '\nrui-compiler = { path = "%s/crates/rui-compiler" }\n[lib]\nproc-macro = true\n' "$repo" >> scan/Cargo.toml
printf '\nscan = { path = "../scan" }\n' >> app/Cargo.toml
cat > scan/src/lib.rs <<'RS'
#[proc_macro]
pub fn components(_: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let mut items = String::new();
    for file in std::fs::read_dir(format!("{root}/src/ui")).unwrap() {
        let p = file.unwrap().path();
        if p.extension().is_some_and(|ext| ext == "rui") {
            let s = std::fs::read_to_string(&p).unwrap();
            rui_compiler::Compiler::default().compile(&s).unwrap();
            items += &format!("include_str!({p:?}),");
        }
    }
    format!("const FILES: &[&str] = &[{items}];").parse().unwrap()
}
RS
cd app
printf '%s\n' 'scan::components!(); fn main() { println!("{}", FILES.len()); }' > src/main.rs
mkdir src/ui
cargo +1.100.0 run --offline
printf '%s\n' 'fn App() -> View { return (<div/>); }' > src/ui/App.rui
cargo +1.100.0 run --offline -v
```

## 其他边界

- **位置与裸文本**：宏内读字符串 `// start\nfn App() -> View {\n    return (<text>你好</text>);\n}`。默认后端中 `App` 的 `start()` 是调用点 2:4（列从 0 起），`byte_range()` 为 `0..0`，`source_text()` 为 `scanner::spans!()`。`live::template` 将裸 `你好` 读成宏调用本身；裸 `Hello  Rui` 报 `quote this text`，带引号的 `"你好"` 值正确但模板范围仍是 `0..0`。实验性 `proc_macro2::fallback::force()` 后 `App` 为 2:3、`12..15`，裸中文模板范围 `39..60`，双空格保留。完整探针用此方式解析，再将生成代码转成字符串、`unforce()` 后重新分词；这不能保留外部文件的 rustc span。
- **真实跨包**：另用仓库 target 缓存，应用和 `widgets` 库各展开宏，`App.rui` 导入 `widgets::Badge`，两包生成的 `render` 均经类型检查。普通 `check`、`run`、`build --release` 通过，Debug / Release 都打印 `src/App.rui + src/Badge.rui`，未调用渲染。将运行时依赖改名为 `ui` 后，生成的 `::rui` 报 E0433；预设 `--features compat` 启用 `extern crate ui as rui;` 后三者通过。不是自动识别别名。
- **诊断与 live**：`App.rui` 局部写 `let _n: u8 = "wrong";`，`cargo +1.100.0 check --offline` 与 `cargo +1.100.0 rui check --offline` 的 E0308 都只指向 `src/main.rs:3:1` 的宏调用。无脚本包未提供 `OUT_DIR`，探针未生成 `.rs.map`。设置 `CARGO_NET_OFFLINE=true`，运行 `cargo +1.100.0 rui dev --manifest-path Cargo.toml --live`，构建成功后报 `no valid live snapshot from rui-build: EOF`；宏没有实现现有快照协议，未进入热更新循环。

未测 Windows / Linux、窗口交互、状态保留、替代映射或快照协议。即使另行解决这些问题，纯新增漏检已足以否决本方案作为默认入口。
