# R6：macOS 系统辅助功能与实听验收

[独立消费方](../tests/consumer/examples/reader.rs)打开一个真实的 `Rui R6 Reader` 窗口。它使用 Rui Kit 的 Table、VirtualList、Button、Select 和两层 Dialog，不用测试渲染器或模拟按键。仓库脚本 `.github/scripts/reader.py` 区分三种证据：

- `status`：只查会话、现有 AX 授权、VoiceOver 状态。成功退出不代表任何界面验收通过。
- `ax`：观察系统通过 AX 暴露的角色、名称、模态和焦点。即使 `ax=pass`，`hearing` 也始终为 `not-tested`。
- `manual`：由已经在用 VoiceOver 的测试者实际操作、听读和记录。**只有这一步的 `hearing=pass` 才算本用例实听通过**，不意味着所有控件、读屏器和平台通过。

## 复跑

需要 macOS 前台桌面、Swift、Python 3 和仓库 Rust 工具链。从仓库根目录执行；诊断时可传 `--binary` 指向其他目标目录。正式汇总要求两次均运行工作区默认的 `target/debug/examples/reader`，且 SHA-256 一致；另核实本次确实由同一候选版本构建。每轮选一个新路径，脚本不覆盖旧记录。

```sh
cargo build --locked -p rui-consumer-tests --example reader
cargo clippy --locked -p rui-consumer-tests --example reader -- -D warnings
python3 -B .github/scripts/reader.py status
python3 -B .github/scripts/reader.py ax --out /tmp/rui-r6-ax.json
python3 -B .github/scripts/reader.py manual --out /tmp/rui-r6-hearing.json
```

脚本不启动读屏器、不请求权限、不解锁、不截图、不录音。锁屏或非控制台时两个验收模式都返回 `blocked`。运行 `ax` 的进程还需已有辅助功能读取权限；人工听读不需要此权限，但需要可交互的终端和已启用的 VoiceOver。未通过、阻塞或观察不完整均退出 2；环境错误、中断、无完整 JSON 不算通过。

## 系统 AX 观察

保持窗口在前台。Swift 只为自己启动的进程创建 AX 对象，匹配精确窗口名后读取属性，不发送 AX 操作。脚本通过私有管道切换应用模型：订单页 → 审阅 → 确认 → 审阅 → 订单页。每阶段最多采样 40 次，至少连续两次满足条件才推进：

1. 订单页没有对话框，两个 `AXTable` 的名称分别为“待审批订单”和“已审批订单”，一个 `AXList` 名为“最近访问”。三个控件故意使用相同数据，不能用行文本或旁边的标题代替控件名称。
2. 打开审阅后应有一个 `AXDialog`，打开确认后两个都在，返回后再剩一个。只有当前顶层的 `AXModal` 和 `AXFocused` 为真，下层对话框和背景控件均未聚焦。自动路径直接切换模型，未聚焦按钮，因而关闭确认后检查的是审阅宿主，而非按钮。
3. 对话框打开期间，应用的 `AXFocusedUIElement` 必须与当前顶层对话框是同一个 AX 对象（`CFEqual`），而非仅文本相同。如果它返回主窗口，脚本仍继续采样后续节点，但保留差异告警，**整项 `ax=fail` 并退出 2**。

AX 名称取 `AXTitle`，空时取 `AXDescription`。每阶段保留最后一次可用样本，`matched` 和 `nodeChecks` 只判定节点检查及采样是否完成；`focusedDialogs` 是逐节点的焦点，`focused`、`targetedDialogs` 和 `windowTarget` 来自应用聚焦对象。最终以 `ax` 为准。失焦、锁屏、系统适配器未暴露属性或采样超时都不能推断为通过。该步骤不验证按键、按钮激活、瞬时模态标志或实际播报。

## 人工听读

保持 VoiceOver 开启，全程由测试者操作。以下 VO 指已配置的 VoiceOver 修饰键；用 VO 导航进入控件、听读名称和角色。激活按钮前也用 Tab 将键盘焦点移到该按钮，以便核对恢复位置。

1. 分别导航到两个表格和一个列表，核对控件本身的名称、角色可辨认，不是只听到相邻静态标题。
2. 聚焦“打开审阅”并激活，听到“审阅订单”及对话框语义；Tab、Shift-Tab 和读屏导航不能穿透到背景订单。
3. 聚焦“配送方式”，核对名称和当前选项。展开后检查“送货”“自取”可读；第一次 Esc 只关闭下拉层，审阅仍在。
4. 聚焦并激活“查看确认”，听到“确认订单”；在上层操作时不应跳回下层的配送方式或订单列表。
5. Esc 后应回到“查看确认”，再按 Esc 回到“打开审阅”；核对每步的键盘焦点和实际播报。

关闭示例，在终端逐项写下听到的内容、焦点与异常，符合时才输入 `y`。空备注或否定结果均不通过；读屏器或桌面在结束检查时不可用则为 `incomplete`。记录为人工观察声明，不是音频证据。

## 正式集成及验收结果

2026-12-24，**正式 Rui 的 AX 自动检查已有通过记录，VoiceOver 实听仍未完成**。框架仍使用注册表的 GPUI 0.3.0；应用不需要提供 Cargo patch，也不需要修改模板。

独立应用的 [Application::try_run](../crates/rui/src/window.rs) 在主线程、创建首个窗口前安装[焦点兼容层](../crates/rui/src/window/macos_focus.rs)。只在可核实宿主代码、类结构与 ABI 时，为进程内 GPUIWindow 添加缺失的焦点查询；注册在本进程内持续到退出，不覆盖已有实现，不修改 NSWindow 或 GPUIPanel。仅转发键窗内由 Rui 标记的 GPUIView，且必须仍直接附着于有焦点实现的内容视图。系统 KVO 包装下核对窗口逻辑类；原生文本编辑器、非键窗、未标记视图或已拆除的适配器走 AppKit 原路径。重入和非主线程查询返回空。单独调用 native::init 不安装它；动态加载的插件不注册进程常驻回调。更新 GPUI 后优先采用上游实现并撤销此层。

本机证据均位于 `dist/runtime-r6.KF53MDsp/`。正式代码在无临时诊断输出、无上游补丁的构建上验证：

- `ax-app6.json` 和 `official/ax.json` 的 Debug 二进制摘要相同。两个独立进程各五阶段节点检查通过，三次模态焦点依次为审阅订单 → 确认订单 → 审阅订单，应用级与节点级焦点合计 6/6 一致。`ax-app7.json` 为 Release 额外复测，五阶段通过（3/3），不混入 Debug 实听记录。
- `ax-duo/run2.log`、`run3.log` 为独立应用的两轮 AppKit 直接检查。切换两个键窗，原生 NSTextField 取得编辑器时应用焦点跟随原生控件，归还后恢复原对话框，关闭前窗后焦点归还另一窗，两个窗口分别关闭一次且进程正常退出。不是内存释放证明或输入法测试。
- 另有重复运行未取得连续两次前台读数，均保持失败：`official/ax-repeat.json`、`ax-app8.json`、`official/ax-debug.json`。最后一次 40 次观察中 34 次确认处于后台。不能推断前两次中断一定是同一原因，也不能用其他轮次补齐。实听机器仍需按上面流程复跑。

## 修复前记录

2026-12-24（UTC+8），示例构建与严格 Clippy 通过。12:26 系统会话锁定，`ax` 与 `manual` 均以 2 退出、状态 `blocked`。12:33 桌面恢复，`axTrusted=true`、`voiceOver=false`，对自己打开的可见窗口实测如下（本机原始记录 `dist/runtime-r6.KF53MDsp/ax-dual.json`）：

| 阶段 | AX 节点数 | 唯一模态且聚焦的对话框 | 应用 AXFocusedUIElement |
|---|---:|---|---|
| 订单 | 26 | 无 | 主窗口 |
| 审阅 | 29 | 审阅订单 | 主窗口，不符 |
| 确认 | 31 | 确认订单 | 主窗口，不符 |
| 返回审阅 | 29 | 审阅订单 | 主窗口，不符 |
| 返回订单 | 26 | 无 | 主窗口 |

两张表及列表的名称、对话框层次、逐节点聚焦和模态均正确，但 **`nodeChecks=pass`、`ax=fail`（退出 2）、`hearing=not-tested`**。没有把节点聚焦当成应用聚焦，也未验证 VoiceOver 播报。

锁定的 `gpui_platform_macos 0.3.0` 在 `src/window.rs:1288` 把 GPUIView 加为 contentView 的子视图并请求其成为 first responder；`:2616` 使用 `SubclassingAdapter::for_window`。`accesskit_macos 0.26.3` 的 `src/subclass.rs` 将 `accessibilityFocusedUIElement` 装在 contentView 上，不是 GPUIView 或 GPUIWindow。此分层与观察的差异相符，但不足以证明具体的 AppKit 事件路由或这是预期行为。SDK 该属性为只读；GPUI 的焦点 API 不提供重设原生查询转发的接口。AccessKit 的 `add_focus_forwarder_to_window_class` 会永久修改整个窗口类，不能只作用于本窗口，故没有采用。后续需要在平台适配层验证焦点转发，包括原生子视图、输入法和窗口销毁；仍需单独进行人工听读。

## 上游隔离对照（不是产品修复）

macOS 27.0.1 (26A434)，aarch64-apple-darwin，Rust 1.100.0，dev、debug=0。使用同一份 `reader.rs`、相同设置和同一个判定脚本；两个独立 Cargo 工程的锁文件只差包名和平台依赖的来源。平台包为 crates.io 的 `gpui_platform_macos 0.3.0`，其 `.cargo_vcs_info.json` 指向 `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`。只在私有副本中为**尚未注册**的 GPUIWindow 实现焦点查询：GPUIView 持有键盘焦点时先查询装有 AccessKit 的 contentView，其他情况下回到 AppKit。没有修改系统类、已加载的类、GPUIPanel、Cargo 缓存源码或产品依赖。

12:36 对四个可见进程依次执行“实验→原版→实验→原版”。两次原版应用聚焦对象均为主窗口（对应顶层对话框 0/6）；两次实验均命中当前顶层对话框（6/6）。四次各五阶段的节点检查均通过。本机证据目录 `dist/runtime-r6.KF53MDsp/ax-probe/` 保存 `focus.patch`、`patched{1,2}.json`、`stock{1,2}.json`、`sha256.txt` 和构建记录。

该对照将问题缩小到了窗口焦点转发，不能据此宣称产品已修复。实验只覆盖默认 GPUIWindow、一个前台窗口、模型切换的模态焦点；未覆盖 GPUIPanel、原生子控件抢占焦点、输入法、多窗口切换及销毁期间的 AX 查询，也未听读。平台层变更需另行审核。

### 复现历史隔离实验

以下仅供回溯。正式代码已含兼容层，若要复现之前的失败基线必须使用修复前的 Rui 源码；对新版本仅应用隔离补丁不能重建旧版对照。

先按上文构建并运行未改动的 reader，再在仓库根目录运行下列命令。使用默认 crates.io 缓存，目录名若不止一个，请将 `src` 改成对应包的唯一真实路径。以下命令只在新建的临时目录应用实验补丁；不要在仓库根或缓存直接应用。

```sh
p=$(mktemp -d)
src=$(printf '%s\n' "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/gpui_platform_macos-0.3.0)
mkdir "$p/src"
cp tests/consumer/examples/reader.rs "$p/src/main.rs"
cp Cargo.lock "$p/"
cp -R "$src" "$p/gpui_platform_macos"
awk '/^```diff$/{on=1;next} /^```$/{on=0} on' docs/r6-reader.md | sed 's/^$/ /' >"$p/focus.patch"
(cd "$p/gpui_platform_macos" && patch -p1 <"$p/focus.patch")
cat >"$p/Cargo.toml" <<EOF
[workspace]
[package]
name = "rui-r6-axis"
edition = "2024"
version = "0.1.0"
[dependencies]
gpui = { version = "=0.3.0", features = ["test-support"] }
rui = { path = "$PWD/crates/rui" }
rui-kit = { path = "$PWD/crates/rui-kit" }
[patch.crates-io]
gpui_platform_macos = { path = "gpui_platform_macos" }
[profile.dev]
debug = 0
EOF
cargo build --offline --manifest-path "$p/Cargo.toml" --target-dir "$p/target"
python3 -B .github/scripts/reader.py ax --binary "$p/target/debug/rui-r6-axis" --out "$p/patched.json"
```

以下差异以平台 crate 根目录为基准，仅供对照：

```diff
--- a/src/window.rs
+++ b/src/window.rs
@@ -413,12 +413,45 @@
     }
 }

+extern "C" fn accessibility_focused_element(this: &AnyObject, _: Sel) -> *mut AnyObject {
+    // SAFETY: Installed only on GPUIWindow. Forward while GPUIView owns keyboard
+    // focus; leave native responders and inactive adapters to AppKit.
+    unsafe {
+        let responder: *mut AnyObject = msg_send![this, firstResponder];
+        if !responder.is_null() && msg_send![responder, isKindOfClass: class!(GPUIView)] {
+            let view: *mut AnyObject = msg_send![this, contentView];
+            if !view.is_null()
+                && msg_send![view, respondsToSelector: sel!(accessibilityFocusedUIElement)]
+            {
+                let focused: *mut AnyObject = msg_send![view, accessibilityFocusedUIElement];
+                if !focused.is_null() {
+                    return focused;
+                }
+            }
+        }
+        if class!(NSWindow)
+            .instance_method(sel!(accessibilityFocusedUIElement))
+            .is_some()
+        {
+            msg_send![super(this, class!(NSWindow)), accessibilityFocusedUIElement]
+        } else {
+            ptr::null_mut()
+        }
+    }
+}
+
 unsafe fn build_window_class(name: &CStr, superclass: &AnyClass) -> *const AnyClass {
     unsafe {
         let mut decl = ClassBuilder::new(name, superclass).unwrap();
         decl.add_ivar::<*mut c_void>(WINDOW_STATE_IVAR);
         decl.add_method(sel!(dealloc), dealloc_window as extern "C" fn(_, Sel));
         native_views::add_window_methods(&mut decl);
+        if name == c"GPUIWindow" {
+            decl.add_method(
+                sel!(accessibilityFocusedUIElement),
+                accessibility_focused_element as extern "C" fn(_, _) -> _,
+            );
+        }

         decl.add_method(
             sel!(canBecomeMainWindow),
```
