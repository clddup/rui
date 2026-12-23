# Rui 0.4.0

Rust 原生桌面 UI 开发预览版。CLI、模板编译器、Rui、Rui Kit 必须同版。应用配置使用独立的 `Rui.toml`。本版新增了桌面菜单、托盘、通知、全局快捷键和登录启动接口，实际支持范围和权限依平台而异。

## 安装

使用 Rust 1.100.0。仓库为私有时，下载附件和首次构建都需要仓库读取权限。如果 Git 已可通过 HTTPS 读取本仓库，直接使用现有登录；否则可通过 GitHub CLI 配置 Git：

```sh
gh auth login --hostname github.com --git-protocol https
gh auth setup-git --hostname github.com
```

在当前终端让 Cargo 通过 Git 拉取私有依赖：macOS / Linux 执行 `export CARGO_NET_GIT_FETCH_WITH_CLI=true`，PowerShell 执行 `$env:CARGO_NET_GIT_FETCH_WITH_CLI = "true"`。不要将访问令牌写入项目清单或 Git URL。

核对 SHA256SUMS 后，解压本平台的 `cargo-rui` 压缩包，将可执行文件放入 PATH；或者从仓库安装：

```sh
cargo install --locked --git https://github.com/clddup/rui --tag v0.4.0 cargo-rui
cargo rui new my-app
cd my-app
cargo run
```

首次构建需要联网和对应平台的原生构建依赖。请提交应用生成的 Cargo.lock。VSIX 使用 PATH 中的 cargo-rui 作为语言服务器。包含本地源码的完整 SDK 仅面向 Apple Silicon；其中的 CLI 使用随包源码。应用仅本地签名，未经 Developer ID 签名或公证。Windows 和 Linux 的独立 CLI 包不等于完整桌面 SDK。

## 从 0.3.x 迁移

旧的 script 块和顶层裸模板不兼容。按 Starter 改为与文件同名、返回 View 的函数组件；应用及组件库同步更新 rui、rui-build 和可选 rui-kit 到同一仓库的 v0.4.0，重新生成应用锁文件并运行测试。安装新 CLI 不会自动修改旧项目；回退请恢复项目清单、锁文件和原版 CLI。
