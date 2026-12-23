# Rui 本地开发套件 · macOS / Apple Silicon

## 先试用

- 在 Finder 打开 `Applications/rui-workbench.app`，切换主题、查看禁用状态，或在「数据与弹窗」里对万行表格排序并编辑备注。`Previews` 中是使用系统字体和 Metal 离屏绘制的界面。
- 工作台的状态栏图标可切换「在菜单栏显示名称」。从托盘、文件菜单或 Dock 菜单选择「新建窗口」，关闭最后一个窗口默认退出。应用图标和托盘图标分别配置，见 `rui/docs/tooling.md` 和 `rui/docs/windows.md`。
- `Applications/rui-starter.app` 是临时清单，回车添加、半选、全选和清除已完成，关闭后清空。
- 如需持久化示例，在本目录的终端运行 `./bin/rui-notes "$HOME/my-rui-notes.json"`。使用专用数据文件，不要由多个进程同时编辑。修改多行正文并保存，退出后用同一命令重开。

## 新建应用

开发需要 Xcode 命令行工具、Rust 1.100.0 和 Cargo。首次构建需要下载依赖，SDK 不包含系统工具链或第三方依赖缓存。先把本目录放在固定位置，随后在这里打开终端。将下例的应用路径改成尚不存在的目录。

```sh
sdk="$PWD"
app="$HOME/my-rui-app"
"$sdk/bin/cargo-rui" new "$app" --rui-path "$sdk/rui" && cd "$app" && cargo +1.100.0 run
```

修改应用的 `src/App.rui`。Rui 0.4.0 是破坏性更新：只支持函数组件，不接受 0.3.x 的 `<script>` 或顶层裸模板。Rust 模块项直接写在顶层，组件函数名与文件同名。例如下面的无状态组件每次渲染重新计算 `title`；需要跨帧保存数据时使用 `State`。

```jsx
fn App() -> View {
    let title = "我的应用";
    return (
        <text>{title}</text>
    );
}
```

关闭应用窗口后，在同一个终端中选择需要的操作。命令行工具可直接运行，无需安装到全局；执行构建和预览时请使用 Rust 1.100.0。只在信任的项目中运行 Cargo。

```sh
"$sdk/bin/cargo-rui" check
"$sdk/bin/cargo-rui" dev --manifest-path Cargo.toml --live
"$sdk/bin/cargo-rui" bundle --manifest-path Cargo.toml
```

`--live` 仅对返回模板中的静态文字和核心标签上的静态内置工具类保留状态并即时更新。修改 `.rui` 返回模板括号外的 Rust 逻辑（如上例的 `let`）会停止旧预览并提示重建，请重新执行 `dev --live` 命令。修改模板结构、模板内表达式或外部 `.rs` 文件时，工具保留最后一次有效预览并提示重建，需退出再启动。

在新应用的 `Rui.toml` 中修改 `[app]` 的 `name` 和 `identifier`，在 `[bundle]` 下用 `icon` 指定正方形 PNG。版本号仍由 `Cargo.toml` 提供；命令行同名参数只覆盖本次打包。应用包默认写入 Cargo 构建目录下的 `bundle`，不替换已有文件。新应用以绝对路径依赖本套件的 `rui` 源码树，移动套件后请更新 `Cargo.toml` 的依赖路径。保留应用自己的锁文件。

## 编辑器与扩展

VS Code 1.91+ 中执行 Developer: Install Extension from Location…，选择本套件的 `vscode` 目录，已附带运行依赖。将用户级 `rui.serverPath` 设为本目录下 `bin/cargo-rui` 的绝对路径并重载。只有受信任工作区才启动语言服务。桌面程序运行时不需要 Node.js。跨包模板跳转要求同一授权根内的相对路径依赖；生成项目中的 SDK 绝对路径供 Cargo 编译，不提供到 Kit 源码的跨包跳转。

`rui/README.md` 包含手工接入方法。`rui/docs/components.md` 说明模板、默认属性和插槽；`rui/docs/architecture.md` 介绍如何独立封装组件库；`rui/docs/kit.md` 列出可用控件；`rui/docs/release.md` 提供制包和验收方法。

本套件使用本机临时签名，不含 Apple 公证，不代表获得公开分发授权。应用不依赖此套件目录中的源码即可运行。
