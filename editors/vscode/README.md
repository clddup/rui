# Rui for VS Code（本地扩展）

面向 Rui 0.4.0 的函数组件语法，请使用同版 CLI。0.3.x 的 `<script>` 和顶层裸模板不再支持。顶层模块项、组件函数中的 Rust 语句和模板内的 `{…}` 表达式使用 VS Code 自带的 Rust 语法。`return (...);` 内支持标签、属性、字符串、注释、`{#if}` / `{:else}`、`{#each}`、`{#presence fade = state.open}`、`{#provide}` 及 `<slot />`、`<fill name="…">` 高亮。支持 `()`、`[]`、`{}` 配对和双引号自动闭合。

## 本地安装

需要桌面版 VS Code 1.91+（启用内置 Rust Language Basics）、Node.js 22+ 和 npm。不需要 TypeScript、打包工具或全局 npm 安装。

1. 将 `editors/vscode` 复制到仓库外的固定目录，在副本中安装运行依赖。例如从 Rui 源码根目录执行（macOS / Linux）：

   ```sh
   dest="$HOME/.local/share/rui-vscode"
   mkdir -p "$dest"
   cp -R editors/vscode/. "$dest/"
   npm ci --prefix "$dest" --omit=dev --ignore-scripts --no-bin-links
   ```

2. 在 VS Code 命令面板运行 **Developer: Install Extension from Location...**，选中上述含 `package.json` 的目录。按提示重载窗口，打开 `.rui` 文件，状态栏应显示 **Rui**。仅临时试用也可以改用 `code --extensionDevelopmentPath="$dest" examples/starter/src/App.rui`。

## 连接语言服务器

扩展只在受信任的工作区中通过标准输入输出启动 `cargo-rui lsp`，只同步本地 `file:` 的 Rui 文档。扩展不会下载、编译或安装服务器。在受限模式下仍可使用语法高亮和括号配对。

确保 VS Code 的 `PATH` 能找到支持 `lsp` 子命令的 `cargo-rui`。不想全局安装时，可在 Rui 源码根目录手动运行 `cargo build --locked -p cargo-rui`，然后在 VS Code **用户设置**中填写可执行文件的绝对路径，不带 `lsp` 参数：

```json
{ "rui.serverPath": "/absolute/path/to/rui/target/debug/cargo-rui" }
```

更改路径后执行 **Developer: Reload Window**。若启动失败，查看 **输出 → Rui**，并确认该可执行文件的 `--help` 列出了 `lsp`。

在 `src/App.rui` 中试用以下无状态组件：

```jsx
fn App() -> View {
    let title = "Rui";
    return (
        <div>{title}</div>
    );
}
```

在返回模板的 `<di` 后触发建议，应看到 `div` 补全。格式化只调整模板缩进，根元素缩进 8 个空格，每层再加 4 个空格。若在文件顶层写 `use crate::widgets::Card;`，可在返回模板中的 `<Card />` 上跳转到 `src/widgets/Card.rui` 的组件函数名 `Card`，也可补全其公开的 `Props` 字段。

悬停查看组件签名、Props 文档、字段类型和显式默认值。`rui::asset!("icons/")` 的双引号内可补全当前包的 SVG 键。跨包跳转仅解析同一授权根下使用相对 `path` 的直接依赖（含显式成员从 `workspace.dependencies` 继承的路径）和明确导出的模板；若只打开应用子目录，同级组件库不在授权范围内。脚手架写入的 SDK 绝对路径用于 Cargo 编译，不支持跳转到 SDK 内部。

高亮不依赖服务器。可通过 **Developer: Inspect Editor Tokens and Scopes** 查看 Rust 片段的 `source.rust` 和模板指令的 `keyword.control.rui`。嵌入 Rust 语法不代表在组件内运行 rust-analyzer。
