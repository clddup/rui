"""R6 macOS diagnostics. Read-only AX observation is NOT a hearing test."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys


# Keep AX calls and the child Process in the same program. Never accept a PID,
# use a system-wide element, or ask for a permission prompt.
SWIFT = r'''
import AppKit
import ApplicationServices

func unlocked() -> Bool {
    guard let info = CGSessionCopyCurrentDictionary() as? [String: Any],
          info["kCGSSessionOnConsoleKey"] as? Bool == true else { return false }
    return info["CGSSessionScreenIsLocked"] as? Bool != true
}
func get(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success
        else { return nil }
    return value
}
func text(_ el: AXUIElement, _ attr: String) -> String {
    get(el, attr) as? String ?? ""
}
func title(_ el: AXUIElement) -> String {
    let t = text(el, "AXTitle")
    return t.isEmpty ? text(el, "AXDescription") : t
}
func sample(_ app: AXUIElement) -> [String: Any]? {
    guard let windows = get(app, "AXWindows") as? [AXUIElement],
          let root = windows.first(where: { title($0) == "Rui R6 Reader" }),
          get(app, "AXFrontmost") as? Bool == true,
          get(root, "AXMinimized") as? Bool != true else { return nil }
    var tables: [String] = [], lists: [String] = [], dialogs: [String] = []
    var focusedDialogs: [String] = [], focusedOther: [String] = [], targetedDialogs: [String] = []
    var focusTarget: AXUIElement?
    if let target = get(app, "AXFocusedUIElement"),
       CFGetTypeID(target) == AXUIElementGetTypeID() {
        focusTarget = (target as! AXUIElement)
    }
    var modal: [String] = [], stack = [root], count = 0
    while let node = stack.popLast() {
        count += 1
        if count > 400 { return nil }
        let role = text(node, "AXRole")
        let focused = get(node, "AXFocused") as? Bool == true
        if role == "AXTable" { tables.append(title(node)) }
        if role == "AXList" { lists.append(title(node)) }
        if text(node, "AXSubrole") == "AXDialog" {
            dialogs.append(title(node))
            if focused { focusedDialogs.append(title(node)) }
            if let focusTarget, CFEqual(node, focusTarget) { targetedDialogs.append(title(node)) }
            if get(node, "AXModal") as? Bool == true { modal.append(title(node)) }
        } else if focused && !CFEqual(node, root) {
            focusedOther.append(role + ":" + title(node))
        }
        if let children = get(node, "AXChildren") as? [AXUIElement] {
            stack += children
        }
    }
    return ["tables": tables, "lists": lists, "dialogs": dialogs, "modal": modal,
            "focused": focusTarget.map(title) ?? "", "nodes": count, "focusedDialogs": focusedDialogs,
            "focusedOther": focusedOther, "targetedDialogs": targetedDialogs,
            "windowTarget": focusTarget.map { CFEqual(root, $0) } ?? false]
}
func matches(_ tree: [String: Any], _ top: String) -> Bool {
    if top.isEmpty {
        return (tree["dialogs"] as? [String]) == [] &&
               (tree["tables"] as? [String])?.sorted() == ["待审批订单", "已审批订单"].sorted() &&
               (tree["lists"] as? [String]) == ["最近访问"]
    }
    let layers = top == "确认订单" ? ["审阅订单", "确认订单"] : ["审阅订单"]
    // Keep collecting later stages if the only mismatch is the parent window
    // being reported as the target. This is a node check, NOT an AX pass.
    return (tree["dialogs"] as? [String])?.sorted() == layers.sorted() &&
           (tree["modal"] as? [String]) == [top] && (tree["focusedDialogs"] as? [String]) == [top] &&
           (tree["focusedOther"] as? [String]) == [] &&
           (tree["windowTarget"] as? Bool == true || (tree["targetedDialogs"] as? [String]) == [top])
}
func collect(_ binary: String) throws -> [[String: Any]] {
    let child = Process(), pipe = Pipe()
    child.executableURL = URL(fileURLWithPath: binary)
    child.standardInput = pipe
    child.standardOutput = FileHandle.standardError
    child.arguments = ["--ax"]
    try child.run()
    defer {
        pipe.fileHandleForWriting.closeFile()
        for _ in 0..<20 where child.isRunning { Thread.sleep(forTimeInterval: 0.05) }
        if child.isRunning { child.terminate() }
    }
    let app = AXUIElementCreateApplication(child.processIdentifier)
    var records: [[String: Any]] = []
    for (command, top) in [("", ""), ("review", "审阅订单"), ("confirm", "确认订单"),
                           ("review", "审阅订单"), ("orders", "")] {
        guard child.isRunning, unlocked() else { break }
        if !command.isEmpty { try pipe.fileHandleForWriting.write(contentsOf: Data((command + "\n").utf8)) }
        var last: [String: Any] = [:], consecutive = 0
        var lastWindowTarget: Bool?, unavailable = 0, background = 0
        for _ in 0..<40 {
            Thread.sleep(forTimeInterval: 0.125)
            guard child.isRunning, unlocked() else { break }
            if let current = sample(app) {
                last = current
                let windowTarget = current["windowTarget"] as? Bool
                if !top.isEmpty && lastWindowTarget != windowTarget { consecutive = 0 }
                lastWindowTarget = windowTarget
                consecutive = matches(current, top) ? consecutive + 1 : 0
                if consecutive >= 2 { break }
            } else {
                unavailable += 1
                if get(app, "AXFrontmost") as? Bool == false { background += 1 }
                consecutive = 0
            }
        }
        last["expectedTop"] = top
        last["matched"] = consecutive >= 2
        last["unavailableSamples"] = unavailable
        last["backgroundSamples"] = background
        records.append(last)
        if consecutive < 2 { break }
    }
    return records
}
let trusted = AXIsProcessTrusted(), desktop = unlocked()
var result: [String: Any] = ["voiceOver": NSWorkspace.shared.isVoiceOverEnabled,
                            "axTrusted": trusted, "desktopAvailable": desktop]
if CommandLine.arguments.count == 2 && trusted && desktop {
    result["stages"] = try collect(CommandLine.arguments[1])
}
print(String(decoding: try JSONSerialization.data(withJSONObject: result), as: UTF8.self))
'''


def inspect(binary=None):
    args = ["/usr/bin/swift", "-"]
    if binary:
        args.append(str(binary.resolve(strict=True)))
    return json.loads(subprocess.run(args, input=SWIFT, text=True, check=True,
                                     timeout=75, stdout=subprocess.PIPE).stdout)


STEPS = (
    "两张表分别读出待审批订单、已审批订单，列表读出最近访问",
    "打开审阅后读出审阅订单，焦点和导航没有穿透背景",
    "配送方式可读，第一次 Esc 仅收起下拉框",
    "打开查看确认，读出确认订单，焦点和导航不穿透下层",
    "Esc 返回查看确认，再按 Esc 返回打开审阅，焦点朗读正确",
)


def manual(binary, result):
    if not (result["voiceOver"] and result["desktopAvailable"]):
        return "blocked"
    print("按 docs/r6-reader.md 完成以下步骤并关闭示例，再记录实听内容：")
    for step in STEPS:
        print("-", step)
    subprocess.run([binary.resolve(strict=True)], check=True)
    result["after"] = inspect()
    if not (result["after"]["voiceOver"] and result["after"]["desktopAvailable"]):
        return "incomplete"
    observations = []
    for step in STEPS:
        note = input(step + "，实际听到/观察到：").strip()
        passed = input("是否符合？[y/N] ").strip().lower() == "y"
        observations.append({"step": step, "note": note, "passed": bool(note) and passed})
    result["observations"] = observations
    return "pass" if all(row["passed"] for row in observations) else "fail"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("status", "ax", "manual"))
    parser.add_argument("--out", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/examples/reader"))
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("macOS desktop required")
    if args.out and args.out.exists():
        parser.error("choose a new output file")
    if args.mode == "manual" and not sys.stdin.isatty():
        parser.error("manual requires a human observer on a terminal")
    binary = args.binary.resolve(strict=True) if args.mode != "status" else None
    if binary:
        before = hashlib.sha256(binary.read_bytes()).hexdigest()
    result = inspect(binary if args.mode == "ax" else None)
    result.update(mode=args.mode, utc=datetime.now(timezone.utc).isoformat())
    if args.mode == "manual":
        result["hearing"] = manual(binary, result)
    else:
        result["hearing"] = "not-tested"
    if args.mode == "ax":
        stages = result.get("stages", [])
        nodes = len(stages) == 5 and all(row["matched"] for row in stages)
        if "stages" in result:
            result["nodeChecks"] = "pass" if nodes else "fail"
        # A modal node with AXFocused=true is necessary but insufficient. The
        # app's AXFocusedUIElement must identify that same node by CFEqual.
        passed = nodes and all(row.get("targetedDialogs") == [row["expectedTop"]]
                               for row in stages if row["expectedTop"])
        if any(row.get("expectedTop") and row.get("windowTarget") for row in stages):
            result["warning"] = "AXFocusedUIElement targets host window, not dialog"
            passed = False
        result["ax"] = ("pass" if passed else "fail") if "stages" in result else "blocked"
    if binary:
        official = Path(__file__).resolve().parents[2] / "target/debug/examples/reader"
        if hashlib.sha256(binary.read_bytes()).hexdigest() != before:
            sys.exit("reader executable changed during observation")
        result["binary"] = {"sha256": before, "workspaceReader": binary == official}
    report = json.dumps(result, ensure_ascii=False, indent=2)
    print(report)
    if args.out:
        with args.out.open("x", encoding="utf-8") as output:
            print(report, file=output)
    if args.mode != "status" and result.get("ax", result["hearing"]) != "pass":
        sys.exit(2)


if __name__ == "__main__":
    main()
