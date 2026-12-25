# Rui for Winc 0.2.0

适用于 Winc 0.3.1030 及以上版本和 Rui 0.4 函数组件。插件 ID 保持为 `rui-local.rui`。原有的语法高亮、注释和缩进规则仍可离线使用，0.2.0 新增代码片段和语言服务。

## 安装与升级

1. 打开「设置 → 插件 → 添加插件」，选择 ZIP 或包含 `plugin.json` 的目录。找不到插件设置时，先在「设置 → 模块」中启用插件。
2. 启用 Rui，重新打开项目目录和 `.rui` 文件。从 0.1.0 升级时，Winc 可能会要求确认新增的进程权限。
3. 语言服务默认开启。插件只声明 `cargo-rui` 的进程权限，启动参数固定为 `lsp`，使用标准输入输出通信。Winc 0.3.1030 对语言服务器按程序名授权。插件不下载 CLI，不执行项目构建。只需高亮和片段时，可关闭插件设置中的「启用 Rui 语言服务」。

使用语言服务时，请确认 Winc 的 PATH 中能找到与项目相配的 `cargo-rui`。在 Rui 源码根目录可执行以下命令安装当前版本。

```sh
cargo install --locked --path crates/cargo-rui --features local-source
cargo-rui --help
```

更改 PATH 后重启 Winc。补全使用 CLI 内置的 Kit 接口和图标索引。若只有新版组件缺少候选，请更新 CLI。Windows 可用 `Get-Command cargo-rui` 检查实际路径。

## 代码片段

在 `.rui` 文件中输入前缀并选取片段。组件名应与文件名一致。片段中的 Kit 控件需在文件顶部导入，事件方法和业务数据由应用提供。

| 前缀 | 插入内容 |
| --- | --- |
| `ruiapp`、`ruiprops`、`ruistate` | 函数组件、属性和本地状态 |
| `ruiif`、`ruieach`、`ruitheme` | 条件分支、带键循环和主题上下文 |
| `ruiflex`、`ruislot`、`ruifill` | 弹性容器、默认插槽和具名内容 |
| `ruibutton`、`ruisearch` | Button 和 SearchField |
| `ruiicon`、`ruiimage` | Lucide 图标和应用位图 |

## 验证语言服务

用 Winc 打开包含 `Cargo.toml` 的项目目录。以 `cargo rui new` 创建的项目为例，在 `src/App.rui` 中试用以下组件。

```jsx
use rui_kit::Icon;

fn App() -> View {
    return (
        <div class="flex items-center gap-2">
            <Icon name="rui:search" size={16.}/>
            <text>搜索</text>
        </div>
    );
}
```

- 在 `<di`、静态 `class="flex "` 和 `name="rui:sear"` 中触发补全。将 `</div>` 改成 `</text>` 检查诊断，然后撤销。
- 若同包有 `src/Card.rui`，在顶层添加 `use crate::Card;` 后可在 `<Card/>` 上请求悬停和定义跳转。Kit 内置声明没有本地源码位置。
- 文档格式化由 LSP 提供，只调整模板缩进。可用 `cargo rui fmt src/App.rui` 单独格式化文件。完整 Rust 类型检查请用 `cargo rui check --all-targets`。

## 检查效果

打开仓库中的 `examples/starter/src/App.rui`，检查以下内容。

- Rust 泛型、函数、宏和注释与返回模板分开着色。
- `<div>`、`<Button>`、普通属性和 `onClick` 事件按类别着色。
- 静态 `class` 字符串中的 `hover:`、`[14px]` 和 `[#FAF9F6]` 等值有单独的高亮规则。
- `{#if}`、`{:else}`、`{#each}`、`{#provide}`、`{#provide_eq}`、`{#presence}` 及结束标记使用关键字颜色。表达式和 `style={{...}}` 内的比较符不会结束标签。

## 本地打包

在 Rui 仓库根目录运行，第二条命令会在当前目录生成 ZIP。

```sh
winc plugin check editors/winc
winc plugin pack editors/winc
```
