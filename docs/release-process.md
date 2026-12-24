# Rui 版本发布流程

**分支推送、PR 和合并只跑 CI；仓库所有者推送新版本 Tag 即确认发布，不需要二次审批。** 下文以 `v0.4.0` 为例，不表示已有该标签或可下载的 Release。当前可执行的本地制包和平台支持范围见[版本验收](release.md)。

**自动验证的边界**：发布工作流的 Git 消费者在 new、build、check、test 后，从未加测试依赖的应用执行 bundle（macOS 检查签名与 plist，Windows/Linux 校验归档和可执行文件）。再在临时项目启用 GPUI test-support，执行 Live 文字、颜色和计数保持回归。两步后分别重新核对 Rui 锁定来源。Live 是测试窗口，不是平台实机验证。Tag 推送前由发布负责人对同一源码核对 [R6 记录](r6-acceptance.md)；脚本单测和打包成功都不代替现场验收。

## 一、用户拿到什么

**安装时选版本，创建时锁版本，已有项目只在用户主动升级时改变。** 首阶段用 GitHub Releases 分发，Git Tag 供应 Cargo 依赖，不要求开发者手动克隆 Rui，不依赖 crates.io 上的同名包。

| 入口 | 行为 |
| --- | --- |
| 初次安装 | 从 [Latest Release](https://github.com/clddup/rui/releases/latest) 选择平台包，解压并将 CLI 放入 PATH。安装说明同时提供带明确 `--tag vX.Y.Z` 的 Cargo 源码安装命令。 |
| 创建项目 | 在普通目录执行 `cargo rui new my-app`，然后 `cd my-app`、`cargo run`。CLI 0.4.0 生成固定到 `v0.4.0` 的项目，不查网络上的最新版。 |
| 复现构建 | 首次解析成功后提交应用自己的锁文件；CI 使用 `cargo build --locked`。换机器无需原作者的路径，首次构建仍需能读取 Git 仓库、工具链和第三方依赖。 |
| 升级 | 安装新 CLI 只影响后续新建的项目。现有应用和自建组件库一起更新 Rui 来源与版本、重新解析锁文件、检查迁移说明并跑测试；失败时恢复原清单、锁文件和配套工具。 |

私有仓库的 Release、源码和 Git 依赖仅对有读取权限的账号开放。登录与安装见[发布说明](../RELEASE.md#安装)。发布不会更改仓库可见性。

不建浮动的 `latest` Git Tag。[Cargo 的 tag](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#choice-of-commit) 是具体 Git 引用，并不会查询 [GitHub 最新正式版](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)。首次先用 Release 页面做稳定入口；以后若增加安装器，解析一次最新正式版后就按具体版本下载、校验，不能在安装途中再次解析 latest。

### 两种项目来源必须分开

- **发布版 CLI**：将 Starter、应用配置模板、工具链信息和 Release 构建配置编进 CLI。生成的 `rui`、`rui-build` 和可选 `rui-kit` 都使用同一个仓库 URL、相同 Tag、相同精确版本。不复制框架工作区的路径锁文件，不使用编译机路径，不依赖 Cargo 的 Git 缓存目录。安装自正式 Tag 的 CLI 也必须走这条路径。
- **本地开发与完整 SDK**：保留当前本地源码体验。显式 `--rui-path` 最高优先级；完整 SDK 使用随包源码。发布版不能因为当前目录碰巧存在另一份 Rui 就改用路径依赖。文档区分发布版与开发版构建方式，不按当前路径猜发布渠道。
- **一个项目只用一种来源**：应用、第三方组件库、Kit、构建器必须解析到同一份 Rui。发布验收检查独立应用锁文件中所有 Rui 包的版本、Git 来源和提交，拒绝同版本的 Git、路径混用；不会自动修改已有项目。

## 二、版本和分支

| 对象 | 规则 |
| --- | --- |
| 框架 | `crates/` 下的 9 个包（含 CLI）同版。所有框架包继承根清单 `workspace.package.version`。准备 PR 时同步 `workspace.dependencies` 的内部精确约束、锁文件和[发布说明](../RELEASE.md)；任一与 Tag 不符都会阻止发布。 |
| 应用与工具 | 示例、测试、xtask 和用户应用独立版本。编辑器插件使用自己的版本，清单记录内置或要求的 Rui LSP 版本；仅插件修复无需重发框架。 |
| 兼容性 | 0.x 补丁只做兼容修复；破坏性变更放在次版本，附迁移说明。0.4.0 必须写明旧模板不兼容。应用版本与框架版本无关。 |
| 分支 | 日常开发走 `main`，短分支提发布 PR。首阶段不长期维护 develop、release 分支。需要给旧系列打补丁时，从对应 Tag 开 `hotfix/X.Y` 短期修复分支，修复同步回主线；旧系列补丁不抢占最新稳定入口。 |
| 候选与正式版 | 本地演练不占正式 Tag；推送后的候选附件用提交 SHA 和运行编号标识，通过验收前仅作为 CI 产物保存。正式版使用 `vX.Y.Z`。当前打包工具只支持三段数字；暂不引入公共 RC，未来需先验证预发布版本解析、精确约束、平台资源和预发布渠道。 |

## 三、一次发布怎么走

**只有 `clddup/rui` 的所有者推送新建的 `vX.Y.Z` Tag 才能发版。** 轻量标签和带注释标签均可。判断依据是 GitHub 上的推送账号，不是提交作者或 Tag 上的署名。

| 事件 | 结果 |
| --- | --- |
| PR、分支推送、合并发布 PR、修改版本号 | 只跑日常 CI，不创建 Tag、Release 或发布附件。 |
| 手动运行 CI | 可运行桌面验证，不进入发布流程。 |
| 仅在本地打 Tag | 远端无事件。 |
| 所有者推送新版本 Tag | 自动验收，通过后上传并发布；一次只推一个版本。 |
| 非所有者推送或重跑、删除或强推标签、`latest`、`v0.4.0-rc.1` | 不允许发布。 |

发布工作流仅配置 [`on.push.tags`](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#onpushbranchestagsbranches-ignoretags-ignore)，用 `'v[0-9]+.[0-9]+.[0-9]+'` 预过滤，不设分支或手动发版入口。

| 阶段 | 执行内容 |
| --- | --- |
| 1. 确认身份与版本 | 检查仓库、推送者账号及 ID、当前运行发起人。核对 Tag、根版本、内部依赖和发布说明。将远端 Tag 解析到提交，与事件和检出的 SHA 比对。 |
| 2. 核对分支 CI | 同一 SHA 必须在 `main` 或本系列 `hotfix/X.Y` 历史中，且对应分支的 push CI 已成功。未完成、取消和失败均不放行。 |
| 3. 制包与复验 | 从该 SHA 构建三平台 CLI、SDK、源码和 VSIX。新项目从实际 Git Tag 解析依赖并核对锁文件。所有必需任务通过后生成清单与校验和。 |
| 4. 自动发布 | 再次核对所有者、Tag、SHA 和附件摘要。基于已有 Tag 创建草稿，回读全部附件校验后发布，不补建 Tag，不替换已发布的文件。旧系列补丁不抢占 Latest。 |
| 5. 下载验证 | 独立只读任务通过 GitHub CLI 下载 Linux CLI 和校验和，比对候选摘要，解压并新建、构建、检查和测试应用。 |

**权限边界**：不依赖受保护 Tag、GitHub Environment 或审批人。工作流默认只读；只有 `publish` 任务具备 `contents: write`，不执行候选产物。消费者验证仅在解析 Git 依赖时使用只读令牌和仓库专用的临时 Git 凭据助手，不把令牌传给应用编译脚本。原始发起人与[重跑发起人](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#github-context)都必须是所有者，重跑发布任务时再次检查。

这些检查约束本工作流，不是服务器端的 Tag 写保护。没有规则集时，不能阻止有写权限的人移动标签或修改工作流。保持仓库写权限仅限可信维护者，不要删除、移动或复用版本 Tag。

## 四、首发必须通过的检查

- **框架**：沿用[现有验收标准](release.md)，运行格式化、严格 Clippy、锁定测试、源码归档解压、独立应用与第三方组件库测试；另跑全新解析。普通分支推送和 PR 在 Linux 跑完整运行时、Kit 与消费者测试，并在 Windows 验证桌面单测。发布流程通过 `workflow_call` 复用 CI，同时开启三端桌面构建与可选 Linux 托盘测试。
- **平台**：三端基础 CI 必过。每个承诺的目标另在本机架构上构建并链接应用，验证 CLI、资源及桌面交互。首发优先 macOS Apple Silicon；Windows/Linux 通过何种测试就标何种状态，未验不提供对应正式包。当前本地 ad-hoc 签名不当作公开签名、公证。
- **外部消费者**：用干净的 Cargo 环境分别验证预编译 CLI 和从 Tag 安装的 CLI。删除模板源码与安装时的 Git 缓存后，仍能离线生成项目；首次联网构建后再验证锁定构建。项目创建在含空格和中文的目录，验证编辑、诊断、热更新和可用平台的打包。确认清单无开发机路径、没有 `main` 或 `latest` 依赖。
- **升级与回退**：第二个正式版本起，用上一版项目验证新 CLI 不改原锁文件，按迁移说明升级、再恢复旧版本。首版改用两份隔离的候选项目验证版本互不影响。
- **插件**：VS Code 验证安装、语法高亮、跨包补全与跳转；Winc 验证原生包安装和外部 LSP 启动。只有已纳入仓库、可从该提交重建并通过宿主验证的插件才列为正式资产。

### 产物与发布记录

每版必备源码归档、至少一个已验证目标的独立 CLI、SHA-256 校验和、机器可读发布清单和升级说明。当前工作流要求三个目标的 CLI 压缩包、Apple Silicon 完整 SDK、源码包、VSIX、发布说明。Winc 插件尚未纳入仓库，不从本地 dist 复制。VSIX 使用外部同版 CLI，推 Tag 前完成宿主安装验收。清单记录版本、Tag、完整 SHA、目标三元组、工具链、每项交付物的大小及哈希、签名状态和测试证据；校验和覆盖清单和附件，不包含校验和文件自身。哈希核对不代替签名。

## 五、失败、重试和撤回

| 情况 | 处理 |
| --- | --- |
| 推 Tag 前失败 | 修复后重新跑 CI，不推 Tag。 |
| 推 Tag 后遇到临时故障 | 只重跑原 Tag 事件的失败任务，重新核对远端 Tag 与原 SHA。若已有草稿，必须与原摘要一致。不得删 Tag 重推或从分支手动发布。 |
| Tag 已创建，上传中断 | 只允许同一 SHA 和相同摘要继续。已有同名附件先核对；不一致立即停，绝不覆盖。 |
| Tag 已创建，发现需改代码或包 | 旧 Tag 不移动，保留失败记录并明确标记不建议使用。修复后升补丁号，重新走完整流程。 |
| 正式发布后发现严重问题 | 在发布说明置顶警告，若有上一稳定版则恢复其 Latest 入口，通知用户如何回退并发布修复版。首次发布没有上一版时停止推荐下载，不承诺已安装项目会自动回退。 |

建议启用 [GitHub 不可变发布](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases)，发布前备齐全部附件。禁止移动正式 Tag、重用版本号、静默换包。

## 六、所有者操作

1. **准备版本**：修改根版本和内部精确约束，运行 `cargo check --workspace` 更新锁文件。更新 `RELEASE.md` 首行、安装命令、平台、签名说明与迁移指南。运行 `python3 -B -m unittest discover -s .github/scripts`（Python 3.11+）、`actionlint` 和本地验收。
2. **等待 CI**：推送或合并到 `main` 后，等目标提交的分支 CI 成功。确认完整 SHA、交付内容、分发许可和签名策略。SDK 使用 `cargo xtask sdk`，需要有 Metal 的 Apple Silicon、Xcode 和足够磁盘空间。默认使用 `macos-latest`，可用仓库变量 `RUI_SDK_RUNNER` 指定专用临时 Runner 标签。
3. **确认发布**：以下以 0.4.0 为例。先确认当前提交就是通过 CI 的提交，随后由所有者执行：

   ```sh
   git rev-parse HEAD
   git tag v0.4.0
   git push origin refs/tags/v0.4.0
   ```

4. **查看结果**：在 Release 工作流 Summary 查看 SHA 和校验和。上传中断时按第五节重跑失败任务。若最后的下载验证失败，Release 已发布，先检查附件和日志，不要重打标签。

当前面向开发预览，不自动申请签名证书、公证或发布至 crates.io、编辑器市场。
