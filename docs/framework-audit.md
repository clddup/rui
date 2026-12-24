# Rui 0.4.0 框架完成度审查 · 2026-12-24

**实施复核（同日，以下原始审查保留作为对照）**：插槽生命周期差异已修复，原普通与 retained 两个外部项目各复跑三次，均恢复 1、再点 2。增加[卸载、订阅及任务回归](../tests/consumer/src/lifecycle.rs)、[独立库资源合并](components.md)、[多选编辑表格](data.md)、表单错误名称、菜单与对话框缩放测试、[同版 Kit 提示及本机便携包](tooling.md)。两个工作台模板有值级复用，独立文字视图仍是 0/10，不是免重建。Git 消费者已补上 bundle 和 Live 测试步骤，不代表执行了正式 Tag。硬件、系统批准、平台安装和签名仍须单独验收。

**结论：可以用源码开发桌面工具，可以让第三方独立写组件库；不建议作为三平台稳定版交付。** 本次在已有回归之外，复现了一个启用 retained 后才出现的状态丢失问题。应先修正生命周期，不需要为此更换渲染后端。

范围：`refactor/gpui-runtime` 的 `7cd88c9` 加本地表单、弹层、动画和窗口回收修改。已推送提交的[三平台无 GUI CI](https://github.com/clddup/rui/actions/runs/51571490156)通过，不包括这些本地修改。以下区分本轮实测、既有记录和代码审查。按[路线图](roadmap.md)原始勾选计为 67 项已勾、18 项未勾；基准、实机验证和长期选型不是等价工作量，不能换算成产品成熟度百分比。

## 阻断问题：接收方暂时隐藏插槽，保留子树中的本地状态重置

在两个仓库外临时项目中，用 GPUI 测试窗口驱动相同点击。源文件唯一差异是在 Bound 的 Props 上添加 `#[rui::retained(height = 40)]`。父组件始终声明 `<SlotHost show={...}><Bound rev={0}/></SlotHost>`；SlotHost 只在 show 为真时放置 `<slot />`，Bound 返回一个带本地计数的子组件 Counter。没有切换业务键、替换子组件或改变 Bound 的 Props。

1. 先将 Counter 从 0 点到 1，点击宿主开关隐藏一轮，再点开关显示，最后再点一次 Counter。每次点击后等待事件队列排空，记录 Counter 构建读取的状态。
2. 普通对照三次均为 **恢复 1，再点 2**；retained 三次均为 **恢复 0，再点 1**。不是单纯显示了旧文字。另一次改变 rev 的探针也出现重置。
3. 这与[插槽语义](components.md#属性插槽与回调)不一致。[保留边界](../crates/rui/src/retained.rs)在 GPUI 渲染阶段才构造内部子树；隐藏轮未观察到该子组件的新版本构建。具体清理位置还需追踪，不能推断所有缓存、输入框或异步任务都会丢失状态。

临时规避：对可能被接收方隐藏的有状态插槽移除该保留边界，或把需要保留的值交给持续挂载的父组件。普通列表虚拟化与声明方主动移除子树不在本次复现范围内。

## 谁现在可以用

| 使用场景 | 判断 | 验证与边界 |
|---|---|---|
| 设置页、多窗编辑器、文件工作台、只读进程表 | 适合先用 | [五个示例](../examples/)的普通依赖都不需要直接引入 GPUI。Notes 有真实文件读写；工作台目录是内存示例；Monitor 默认使用生成数据。 |
| 第三方组件和主题库 | 可独立开发，分发仍有缺口 | [仓库外模板库](../xtask/fixtures/InboxFrame.rui)、[原生扩展](../tests/widget-lib/)和自定义工具类均能接入。原生控件仍需匹配 Rui 重导出的 GPUI，不能承诺任意版本二进制兼容。 |
| 大数据浏览与选中 | 支持等高虚拟化 | [Rows](data.md)支持按键选择、排序与分页共享替换。可见行变更可能重建可见区域；表格没有横向滚动、变高行、多选和单元格编辑。普通 scroll 非虚拟化。 |
| 专业编辑器、密码登录、无障碍优先的产品 | 不应直接按现有控件承诺 | 缺少完整富文本/代码编辑能力；[普通输入](components.md#内置控件)会向辅助技术暴露内容，不是密码框。真实 IME 候选框、跨屏和读屏未形成完整验证。 |
| 仅安装 CLI 就能交付三平台应用 | 尚未证明 | 本轮验证本地源码路径和 macOS 本地签名；不等于正式 Git Tag、全新机器、Windows/Linux 安装包或受信任签名。 |

## 工程审查

1. **运行时和编译器已有明确分工。** [普通 State](runtime-refactor.md)在事件和有效任务完成时更新，不拦截任意 Rust 字段赋值。共享数据用 Store 选择器；显式投影控制通知，保留视图控制子树复用。依赖树复核：rui 不依赖 rui-kit；rui-build、cargo-rui、widget-contract、xtask 的常规和构建依赖未引入 GPUI。保留[单一 GPUI 后端](render-backend.md)。
2. **自动文字优化不是普遍收益。** 本轮直接读编译器计划：5 个应用 10 个有状态模板，自动文字 **0/10**。首个排除原因：4 个显式 Props、2 个渲染局部变量、2 个非 div 根、1 个显式投影、1 个模块项或 State 形状。Kit 另有 6 个无状态模板，不放进分母。DataDesk 用投影，ProcessGrid 用保留视图；专项对照验证两条路径结果一致。这里统计生成代码，不是实际帧缓存命中率，也不代表所有页面都全量绘制。
3. **组件覆盖面比状态规范成熟。** 六个核心标签、[34 个 Kit 组件](kit.md)。按示例中同名起始标签做静态交叉检查，34 个里出现 33 个；VirtualList 另见[独立消费者](../tests/consumer/src/ListBench.rui)。出现不等于覆盖禁用、只读、错误、键盘和读屏。FormField 的标题和提示已作为独立辅助节点输出，但子输入框仍需 label，错误没有自动关联到编辑器，也未验证是否朗读。
4. **第三方 SVG 不能随库直接合并。** [assets!](../crates/rui/src/assets.rs)只生成本包资源表，Assets 可逐个 with，但没有表对表合并；[Application::assets](../crates/rui/src/window.rs)再次调用替换旧表。库内部 asset! 编译通过，不保证宿主运行时查得到。现状需要宿主统一提供键，或库逐项注册；不是组件契约本身失效。
5. **编辑体验还不等同于直接写 Rust。** [Live](tooling.md#保存时预览)保留状态的范围是静态文本和核心标签的静态内置类。结构、属性和业务逻辑改动要重新构建。LSP 不自动执行依赖代码；本地绝对路径 SDK、Git 依赖、任意重导出不能按普通相对路径模板跳转。项目能编译不表示编辑器能定位其定义。
6. **性能有改善，不能用作整体内存保证。** [行索引对照](performance.md#行索引内存对照)中短 ID 的数据增量下降约 38%，代价是批量按键命中更慢。六组各 1,000 次离屏生命周期未发现整表逐轮滞留，但没有解释可见原生窗口的关闭后波动。历史十万行实窗滚动约 108–112 MB、停滚约 55–58 MB，属于旧探针和特定窗口；不得用 CPUI 截图、离屏或脚手架体积替代当前应用实测。
7. **平台能力不对称。** 原生应用菜单当前仅 macOS；Windows 托盘有实现，Explorer 重启恢复还缺实机验证；Linux 托盘需 linux-tray 和桌面宿主，不支持应用级隐藏，通知撤回也有限制。快捷键和登录启动有 API，系统授权和撤销仍需分平台检查。详见[窗口协议](windows.md)和[平台矩阵](release.md)。

## 交付风险与顺序

**先解决候选一致性。** 使用仓库的 `.github/scripts/r6.py` 比较摘要，旧鼠标批次为 `1aaf49f49380…`，归档 HEAD 为 `7ebfe2526687…`，本地源码为 `b9334e6f7466…`。旧结果有效但只属于旧源码。若在当前改动上形成候选，必须对同一摘要复验鼠标、AX 与 VoiceOver、Windows 托盘与 Explorer。不要边改运行时代码边反复要求人工见证。

**发布流程有两处容易误读。** 仓库的 `.github/workflows/ci.yml` 跑 R6 校验器的反例测试，`.github/scripts/release.py` 检查所有者、版本、分支 CI 等，均不等于自动核验当次桌面见证。[发布流程](release-process.md)要求的外部消费者 Live 和打包，也不在 Git 标签消费者脚本 `.github/scripts/consumer.py` 的 new/build/check/test 中；本地源码及 SDK 的另一路测试不能证明 Git 安装路径。应明确由谁在推 Tag 前核对证据，避免把工作流成功误读为全部通过。

建议按以下可验收的小批次推进，实际外设验证安排在冻结后：

0. **先修复上述生命周期差异**：将对照用例转成正式回归，隐藏恢复应保持 1 → 2；声明方真正移除后应重新从 0 开始，并检查订阅、异步任务、旧回调释放。不要靠全局保活延长已卸载组件的生命。

1. **组件库接入**：宿主和两套库各带 SVG，同名冲突明确报错，搬迁后无源目录也能显示，普通宿主不依赖 GPUI。补齐组件状态矩阵，优先验证表单错误关联、菜单嵌套、缩放和焦点返回。
2. **真实应用压力与开发体验**：在 Monitor、Notes 测采样、筛选、编辑和重排的构建次数、CPU、P95 与内存；只优化确认的热点。用可见空窗和十万行窗口对照回收。验证安装版 CLI 的组件跳转和重建反馈。高级表格能力按应用需求选，不把全部高级控件列为首版前置。
3. **冻结并复验**：纳入新增测试文件，从干净提交重新验收独立项目和 SDK 搬迁。对同一候选完成[桌面验收](r6-acceptance.md)，同步核对 IME、高 DPI、跨屏和系统权限。若对外宣称支持 Windows/Linux 交付，补对应平台成品及安装、运行、移除记录；明确许可、依赖授权和签名范围后再决定发布。

## 复核方法

本机 Apple Silicon，Rust 1.100.0，复用本机依赖缓存。仓库外测试使用临时项目和本地 Rui 路径。沿用锁文件和重新解析依赖两轮均成功，各有 47 项交互等测试通过、0 失败、2 忽略，另有脚手架、反例诊断、Live、签名等检查。两轮脚手架 macOS 本地签名包均为 5,833,650 字节（未压缩），不是桌面应用运行内存。既有本地回归为工作区 403 通过、7 项手动测量忽略，Release 选定组 69 通过；本轮另测自动绑定、八个库的严格文档构建及 20 项发布/验收脚本测试，均通过，不相加充作覆盖率。

```sh
export CARGO_NET_OFFLINE=true
cargo xtask standalone
cargo xtask standalone --fresh
RUI_EXPLAIN=1 cargo check --locked -p rui-kit -p rui-starter -p rui-tint -p rui-monitor -p rui-workbench -p rui-notes
cargo test --locked -p rui-consumer-tests --features binding-probe --test bindings
RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps -p rui -p rui-kit -p rui-build -p rui-compiler -p rui-contract -p rui-style -p rui-syntax -p rui-sourcemap
# 以下两条需要完整仓库，不属于 SDK
python3 -B -m unittest discover -s .github/scripts
python3 -B .github/scripts/r6.py
```

最后一条无参数只打印摘要，不判定 R6 通过。独立项目的 --fresh 表示不预置锁文件，不等于清空 Cargo 缓存。
