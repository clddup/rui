# R6 桌面验收与放行

**状态：暂缓合入。** 已完成的[窗口绘制性能对照](performance.md)、SDK 搬迁和跨平台编译不等于下面三项已通过。三项可在不同设备并行，鼠标与读屏跑在不同会话，不能把读屏时禁用回放的结果混入性能组。验收脚本位于完整仓库或专用验收包，不是面向应用开发者的 SDK 接口。

| 负责人 | 要求与步骤 | 通过条件 | 截至 2026-12-24 本轮证据 |
|---|---|---|---|
| 性能验收员 | Apple Silicon 实际可见桌面，关闭其他性能负载，记录显示器、刷新率、系统、电源、设备；下方手动模式 | 5 组 × 4 轮 × 75 个预热后有效呈现，序号、主题、时钟与前台检查通过，见证人确认手动输入 | v2 实体蓝牙鼠标全组及现场确认通过，详见下表 |
| 可访问性验收员 | 已启用 VoiceOver 的独立交互环境，按[听读步骤](r6-reader.md)实听，另做 AX 树诊断 | 应用 AX 焦点与模态节点一致，5 项观察有实听记录且全通过，焦点无遗漏、无穿透 | 正式 Rui 已集成，Debug、Release 均有完整五阶段 AX 通过记录；VoiceOver 未启用，未实听 |
| Windows 验收员 | 已授权、可丢弃、正常登录的 Windows 桌面，按[Windows 验收](r6-windows.md)手动操作托盘和 Explorer | 8 个顺序回执及背压，提交 ≤150 ms、前台最大间隔 ≤250 ms，重启前后恢复同一 HWND，17 条记录完整 | MSVC 交叉检查和严格 Clippy 通过；未接入 Windows 交互会话 |

**执行顺序**：已完成 [Rui 窗口焦点兼容层](r6-reader.md)的独立评审、双窗切换、原生编辑器接管和关闭回归。固定同一候选后，先过 AX，再做实际听读；另复查输入法候选窗与读屏导航。鼠标与 Windows 可在不同机器并行。独立复审者对照四份证据检查放行。不允许用隔离 GPUI 补丁的通过记录替代产品。集成前的 SDK 不包含这次焦点修复，不能作为新候选发布。

## 1. 固定版本

使用同一份源码，在每个工作副本的根目录执行 `python3 -B .github/scripts/r6.py`（Windows 用 `py -3` 代替 `python3`），保存该次输出的 source 摘要；开始与结束都要核对。摘要覆盖框架、消费者、验收脚本、锁文件与 Rust 版本；不是整个仓库的签名。另记录系统和工具链版本。使用 Python 3.11+ 与仓库指定工具链。在 Mac 建立一个全新证据目录，不覆盖或剪接旧结果：

```sh
mkdir -p dist
D=$(mktemp -d "$PWD/dist/r6-accept.XXXXXXXX")
echo "$D"
python3 -B .github/scripts/reader.py status
cargo fetch --locked --target aarch64-apple-darwin
python3 -B .github/scripts/presentation/build.py "$D/probe"
```

构建器复制工作区代码和锁定版本的 GPUI Apple 源码，只在临时副本接入两个 Metal 观察点，检查锁文件只有 Apple 依赖从注册表切换为同版本本地路径。实际业务走[同一份 epochs 视图](../tests/consumer/examples/epochs.rs)，不修改已安装依赖和正式运行时。

## 2. 真实鼠标输入 → Metal 呈现

```sh
python3 -B .github/scripts/presentation/run.py manual "$D/input" --binary "$D/probe/r6-input"
python3 -B .github/scripts/presentation/run.py manual "$D/input" --report-only
```

每轮在新开的 Rui 窗口内容区，用实体鼠标持续画小圈，不用点击、脚本或辅助输入。保持该窗口前台且完整可见，直到自动切换下一窗口。每窗口超时 90 秒。五组 plain、select、retain、both、native 两正两反。每窗口前 15 笔预热，其后 75 笔纳入统计。保留原始时间和整批摘要；报告每组 300 个合并样本的 P50/P95、四轮各自 P95，以及忙时跳过和过期输入计数。

- 起点是该窗口的 NSEvent 时间，校验其 CGEvent 时间；中间记录 GPUI 回调入口和提交前观察点。Rui 四组保留真正的 Store 异步路径，手写 GPUI 组显式通知，不为凑计数强制刷新。用画布 paint 标记已绘制的更新序号并核对主题，绑定其后该次渲染的 drawable。终点是 Metal 的 `presentedTime`，不是 draw 返回、定时器或下一次回调。该口径不含硬件采样前延迟、像素发光响应，也不等于高速摄影。
- 一次只允许一个待呈现的更新。期间到达的移动事件和跨上一帧排队的旧事件不派发为业务变化，计数单列。因此测的是**被接受输入的串行响应**，不是全量移动吞吐。无效呈现、时序倒置、来源混入、缺帧、失去前台、脚本退出失败均不得放行。没有人工见证不能由事件标记反推物理来源。
- 可另跑 `python3 -B .github/scripts/presentation/run.py quartz "$D/quartz" --binary "$D/probe/r6-input"`。只向本进程定向投递带标记的合成左键事件，要求现有权限。本机 PostToPid 事件没有窗口，进程内检查来源 PID、随机标记和时间戳后，保留原时间戳将事件投递至自身 key window 中心。这段 AppKit 路由也计入时间。**不混入手动移动样本，不算物理输入，不用两者之差推断性能**。
- 性能负责人先记录 plain 四轮波动，再比较各开关；若某组 P95 多轮超出基线范围，独立复跑完整正反序列。可重复退化则逐项关闭 select / retain 定位，不扩大优化；丢更新、过期值和焦点错误先修复再重跑。保留异常批次，不用删除慢帧来获得通过。

### 已核验的手动模式数据

2026-12-24，macOS 27.0.1，Mac15,3，主屏 2560 × 1440 @ 165 Hz，外接电源，蓝牙鼠标。v2 单次完整批次 `mouse-_jax81ey`，20 个窗口各 90 笔，共 1,800 次确认呈现；每窗去掉 15 次预热，共 1,500 笔稳态样本。用同一个探针执行两正两反；未拼入两次中断或合成输入记录。耗时单位为 ms，跳过、过期计数包含预热阶段。

| 组 | 样本 | P50 | P95 | 四轮 P95 | 忙时跳过 | 过期/非有效移动 |
|---|---:|---:|---:|---|---:|---:|
| plain | 300 | 21.509 | 30.649 | 30.702 / 30.777 / 30.462 / 31.183 | 642 | 36 |
| select | 300 | 23.136 | 30.529 | 30.529 / 30.271 / 30.182 / 30.799 | 704 | 48 |
| retain | 300 | 21.739 | 29.871 | 30.209 / 27.636 / 30.132 / 30.320 | 647 | 56 |
| both | 300 | 22.821 | 30.184 | 30.406 / 29.991 / 30.646 / 29.980 | 676 | 52 |
| native | 300 | 20.981 | 27.266 | 27.380 / 29.530 / 28.548 / 25.055 | 602 | 41 |

相对 plain，both 的 P95 低 0.465 ms，但 P50 高 1.312 ms。没有观察到优化组 P95 多轮高于 plain 范围，也不能据此认定整体更快。both 的 P95 仍比 native 高 2.918 ms。记录的是被接收的鼠标移动至 Metal 呈现，不是点击或物理开关到像素发光。已核对 20 份原始记录、设备说明、探针和现场确认摘要。本项通过不代替 VoiceOver 和 Windows。

本机离线复算：`python3 -B .github/scripts/presentation/run.py manual dist/runtime-r6.KF53MDsp/pilot2/runs/mouse-_jax81ey/input --report-only`。完整性清单 SHA-256：`2d7960dc463ad8b7c919975f9ae8ae5096b29dd2df1b7832ca5aabcb9db60ac6`。原始记录在本机验收目录，不进入源码包。

### 历史合成输入诊断（不用于验收）

macOS 27.0.1、Apple M3、Release，`dist/runtime-r6.KF53MDsp/quartz7`。可用 `run.py quartz <目录> --diagnostic` 复算完整前缀轮次，固定退出 2，不能生成完成标志。三轮、15 个进程各 90 次确认呈现，去掉每进程 15 次预热，各组 225 个样本；第四轮首个窗口失去前台。重测也因窗口失焦而中断，没有拼接两批数据。诊断期探针使用单独链接的本地观察库，最终构建脚本将观察代码直接链接进独立探针。不得据此断言框架更快或更慢。

| 合成左键 → Metal，毫秒 | P50 | P95 |
|---|---:|---:|
| plain | 21.702 | 29.742 |
| select | 21.269 | 29.725 |
| retain | 21.269 | 29.637 |
| both | 22.721 | 29.158 |
| native | 20.014 | 28.330 |

## 3. 读屏及 Windows

在测试者自己的读屏会话执行，保持 VoiceOver 已开启。按上述链接完成焦点与播报记录，AX 仅辅助定位。读屏机独立时将结果原样转存至同一个证据目录。

```sh
cargo build --locked -p rui-consumer-tests --example reader
python3 -B .github/scripts/reader.py ax --out "$D/ax.json"
python3 -B .github/scripts/reader.py manual --out "$D/reader.json"
```

Windows 在隔离 VM 交互 PowerShell 运行 `.\.github\scripts\windows-tray.ps1 -IsolatedVM`。只在该 VM 手动重启 Explorer。保留控制台输出与 PASS 对应的唯一 JSONL，复制为 `$D/tray.jsonl`。跳过操作、进程卡住、退出不完整均不可接受。

## 4. 独立复核

三位验收角色各自核对证据后，在 `$D/witness.json` 填入实际验收人别名和所测 source 摘要；只有实际确认实体鼠标、实听、Windows 脚本 PASS 与现场操作后才把对应的 confirmed 设为 true。不能默认代填。

```json
{
  "mouse": {"observer": "", "source": "", "evidence": "", "confirmed": false},
  "ax": {"observer": "", "source": "", "evidence": "", "confirmed": false},
  "voiceover": {"observer": "", "source": "", "evidence": "", "confirmed": false},
  "windows": {"observer": "", "source": "", "evidence": "", "confirmed": false}
}
```

```sh
# 分别将下列四个文件的 SHA-256 写入对应的 evidence，保留原始字节
shasum -a 256 "$D/input/complete.json" "$D/ax.json" "$D/reader.json" "$D/tray.jsonl"
python3 -B .github/scripts/r6.py "$D"
```

缺证据、版本不匹配或失败都返回非零。工具只检查记录完整性和数值条件，不证明记录真实性，也不决定性能回归是否可接受。复审者核对原始日志、异常样本、读屏观察及性能判断后，才可把证据附到同一候选版本并重新评估合入。改动运行时、样例或测量脚本须重新固定版本并复验；最终 SDK 由候选版本重新制包。签名和发布仍需另行授权。
