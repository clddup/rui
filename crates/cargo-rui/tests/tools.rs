use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, Read, Write},
    process::{Command, Stdio},
};

fn cli(command: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cargo-rui"));
    cmd.args(["rui", command]);
    cmd
}

const INPUT: &str = "  <div>\r\n<text>\"𐐀汉\"</text>\n  </div>";
const EXPECTED: &str = "<div>\r\n    <text>\"𐐀汉\"</text>\n</div>";

#[test]
fn fmt_checks_batches_without_writing_invalid_input_or_changing_text() {
    let dir = tempfile::tempdir().unwrap();
    let one = dir.path().join("One.rui");
    let two = dir.path().join("Two.rui");
    fs::write(&one, INPUT).unwrap();
    fs::write(&two, "<div>\n</wrong>").unwrap();
    let rejected = cli("fmt").arg(&one).arg(&two).output().unwrap();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("Two.rui:2:3"));
    assert_eq!(fs::read_to_string(&one).unwrap(), INPUT);
    assert_eq!(fs::read_to_string(&two).unwrap(), "<div>\n</wrong>");

    let script = "  <script>\r\nfn marker() { let s = \"</script>\"; }\n  </script>\n";
    let raw = "alpha >\n    beta /* kept\n   exactly */\n  gamma / >";
    let attr = "label={format!(\n  \"中\\n{}\",\n     4)}";
    let literal = "r#\"first\n<div>\n    {/if}\n\"#";
    let expr = "{if a < b {\n  foo(\"</div>\")\n} else { y }}";
    let comments = " // <ignore/>\r\n  /* <tag>\n  </tag> */\n";
    let source = format!(
        "{script}\t<div>  \n{comments}{{#provide theme}}\n{{#if yes}}\n<text\n{attr}>\n{raw}\n</text>\n{{:else}}\n{{#each rows as row (row.id)}}\n{literal}\n{expr}\n{{/each}}\n{{/if}}\n{{/provide}}\n </div>\n"
    );
    let expected = format!(
        "{script}<div>  \n{comments}    {{#provide theme}}\n        {{#if yes}}\n            <text\n                {attr}>\n                {raw}\n            </text>\n        {{:else}}\n            {{#each rows as row (row.id)}}\n                {literal}\n                {expr}\n            {{/each}}\n        {{/if}}\n    {{/provide}}\n</div>\n"
    );
    fs::write(&two, &source).unwrap();
    let check = cli("fmt")
        .arg("--check")
        .arg(&one)
        .arg(&two)
        .output()
        .unwrap();
    assert!(!check.status.success());
    assert!(String::from_utf8_lossy(&check.stderr).contains("One.rui"));
    assert_eq!(fs::read_to_string(&one).unwrap(), INPUT);
    assert_eq!(fs::read_to_string(&two).unwrap(), source);
    assert!(cli("fmt").arg(&one).arg(&two).status().unwrap().success());
    assert_eq!(fs::read_to_string(&one).unwrap(), EXPECTED);
    assert_eq!(fs::read_to_string(&two).unwrap(), expected);
    assert!(
        cli("fmt")
            .arg("--check")
            .arg(&one)
            .arg(&two)
            .status()
            .unwrap()
            .success()
    );
}

fn lsp(messages: Vec<Value>) -> Vec<Value> {
    let mut child = cli("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for message in messages {
        let body = message.to_string();
        write!(stdin, "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let mut bytes = out.stdout.as_slice();
    let mut replies = Vec::new();
    while !bytes.is_empty() {
        let mut header = String::new();
        bytes.read_line(&mut header).unwrap();
        let len: usize = header
            .strip_prefix("Content-Length: ")
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(bytes.read_line(&mut String::new()).unwrap(), 2);
        let mut body = vec![0; len];
        bytes.read_exact(&mut body).unwrap();
        let reply: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(reply["jsonrpc"], "2.0");
        replies.push(reply);
    }
    replies
}

#[test]
fn lsp_syncs_in_memory_reports_utf16_and_forgets_closed_buffers() {
    let uri = "untitled:示例.rui";
    let doc = json!({"uri":uri});
    let broken = "<div>\r\n<text>\"𐐀汉\"</wrong>\n</div>";
    let replies = lsp(vec![
        json!({"jsonrpc":"2.0","id":"init","method":"initialize","params":{"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"rui","version":1,"text":broken}}}),
        json!({"jsonrpc":"2.0","id":1,"method":"textDocument/formatting","params":{"textDocument":doc}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":INPUT}]}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/formatting","params":{"textDocument":doc,"options":{"tabSize":4,"insertSpaces":true}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":doc}}),
        json!({"jsonrpc":"2.0","id":3,"method":"textDocument/documentSymbol","params":{"textDocument":doc}}),
        json!({"jsonrpc":"2.0","id":4,"method":"unknown"}),
        json!({"jsonrpc":"2.0","id":5,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ]);
    assert_eq!(replies.len(), 9);
    assert_eq!(replies[0]["id"], "init");
    let caps = &replies[0]["result"]["capabilities"];
    assert_eq!(caps["textDocumentSync"]["change"], 1);
    assert_eq!(caps["positionEncoding"], "utf-16");
    assert_eq!(replies[1]["method"], "textDocument/publishDiagnostics");
    let diag = &replies[1]["params"]["diagnostics"][0];
    assert_eq!(
        diag["range"],
        json!({"start":{"line":1,"character":13},"end":{"line":1,"character":18}})
    );
    assert_eq!(diag["message"], "expected </text>");
    assert_eq!(replies[2]["result"], json!([]));
    assert_eq!(
        replies[3]["params"],
        json!({"uri":uri,"version":2,"diagnostics":[]})
    );
    let edit = &replies[4]["result"][0];
    assert_eq!(edit["newText"], EXPECTED);
    assert_eq!(edit["range"]["end"], json!({"line":2,"character":8}));
    assert_eq!(replies[5]["params"], json!({"uri":uri,"diagnostics":[]}));
    assert_eq!(replies[6]["result"], Value::Null);
    assert_eq!(replies[7]["error"]["code"], -32601);
    assert_eq!(replies[8], json!({"jsonrpc":"2.0","id":5,"result":null}));
}

#[test]
fn lsp_completes_unfinished_tags_with_imports_and_locates_symbols() {
    let uri = "file:///not-on-disk.rui";
    let script = "<script>use kit::{Form as Panel, nested::Badge, lower}; const S: &str = \"</script>\"; struct State;</script>\n";
    let prefix = format!("{script}<div>\"𐐀汉\"<");
    let completion = |id, character| json!({"jsonrpc":"2.0","id":id,"method":"textDocument/completion","params":{"textDocument":{"uri":uri},"position":{"line":1,"character":character}}});
    let replies = lsp(vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":format!("{prefix}Pa")}}}),
        completion(1, 11),
        completion(2, 13),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":format!("{prefix}Panel/></div>")}]}}),
        json!({"jsonrpc":"2.0","id":3,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":uri}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ]);
    let all = replies[2]["result"].as_array().unwrap();
    for label in [
        "div", "button", "input", "scroll", "text", "Panel", "Badge", "slot", "fill",
    ] {
        assert!(all.iter().any(|item| item["label"] == label), "{label}");
    }
    assert!(
        !all.iter()
            .any(|item| item["label"] == "Form" || item["label"] == "lower")
    );
    let edit = &replies[3]["result"][0]["textEdit"];
    assert_eq!(edit["newText"], "Panel");
    assert_eq!(
        edit["range"],
        json!({"start":{"line":1,"character":11},"end":{"line":1,"character":13}})
    );
    assert_eq!(replies[4]["params"]["diagnostics"], json!([]));
    let symbols = replies[5]["result"].as_array().unwrap();
    assert!(symbols.iter().any(|s| s["name"] == "State"));
    let panel = symbols.iter().find(|s| s["name"] == "Panel").unwrap();
    assert_eq!(
        panel["location"]["range"]["start"],
        json!({"line":1,"character":11})
    );
}

#[cfg(unix)]
mod components {
    use super::*;
    use std::os::unix::fs::symlink;

    fn open(uri: &str, text: &str) -> Value {
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}})
    }

    fn request(uri: &str, method: &str, character: usize) -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":format!("textDocument/{method}"),"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":character}}})
    }

    #[test]
    fn local_imports_follow_modules_overlays_and_utf16_locations() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let package = root.join("my app");
        fs::create_dir_all(package.join("src/widgets")).unwrap();
        fs::write(package.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        fs::write(package.join("src/Card.rui"), "<button/>").unwrap();
        fs::write(package.join("src/widgets/Card.rui"), "<script>pub struct Props {pub title: String, pub on_sale: bool, pub on_save_now: Option<rui::Callback<u32>>, secret: bool}</script>\r\n/*𐐀*/<text/>").unwrap();
        let root = format!("file://{}", root.display());
        let uri = format!("{root}/my%20app/src/App.rui");
        let card = format!("{root}/my%20app/src/widgets/Card.rui");
        let source = "<script>use crate::{widgets::Card as Panel};</script>\n<div>\"𐐀\"<Panel title=\"x\" onSaveNow={State::save}/></div>";
        let column = |prefix: &str| {
            source
                .split_once('\n')
                .unwrap()
                .1
                .split_once(prefix)
                .unwrap()
                .0
                .encode_utf16()
                .count()
        };
        let complete = || request(&uri, "completion", column("title"));
        let replies = lsp(vec![
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"workspaceFolders":[{"uri":root}]}}),
            open(&uri, source),
            request(&uri, "definition", 11),
            request(&uri, "definition", column("SaveNow")),
            complete(),
            request(&uri, "completion", column("SaveNow")),
            open(
                &card,
                "<script>pub struct Props { pub draft: bool }</script><div/>",
            ),
            complete(),
            json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":card,"version":2},"contentChanges":[{"text":"<broken"}]}}),
            complete(),
            json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":card}}}),
            complete(),
        ]);
        assert_eq!(
            replies[0]["result"]["capabilities"]["definitionProvider"],
            true
        );
        assert_eq!(
            replies[2]["result"],
            json!({"uri":card,"range":{"start":{"line":1,"character":7},"end":{"line":1,"character":11}}})
        );
        assert_eq!(replies[3]["result"]["range"]["start"]["line"], 0);
        assert_eq!(replies[4]["result"].as_array().unwrap().len(), 1);
        assert_eq!(replies[4]["result"][0]["label"], "on_sale");
        assert_eq!(replies[5]["result"][0]["label"], "onSaveNow");
        assert_eq!(
            replies[5]["result"][0]["textEdit"]["range"]["start"]["character"],
            column("onSaveNow")
        );
        assert_eq!(replies[7]["result"][0]["label"], "draft");
        assert_eq!(replies[9]["result"], json!([]));
        assert_eq!(replies[11]["result"], replies[4]["result"]);
    }

    #[test]
    fn rejects_unauthorized_ambiguous_nested_linked_and_oversized_targets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let src = root.join("src");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        fs::write(src.join("nested/Cargo.toml"), "[package]\nname='nested'").unwrap();
        fs::write(src.join("nested/Card.rui"), "<div/>").unwrap();
        fs::write(src.join("Card.rui"), "<div/>").unwrap();
        fs::write(
            src.join("Big.rui"),
            format!("<div/>{}", " ".repeat(1024 * 1024)),
        )
        .unwrap();
        symlink(src.join("Card.rui"), src.join("Link.rui")).unwrap();
        symlink(&src, src.join("alias")).unwrap();
        let root = format!("file://{}", root.display());
        let uri = format!("{root}/src/App.rui");
        let run = |authorized: &str, uri: &str, import: &str| {
            let replies = lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":authorized}}),
                open(uri, &format!("<script>use {import};</script>\n<Panel/>")),
                request(uri, "definition", 2),
            ]);
            replies[2]["result"].clone()
        };
        let local = "crate::Card as Panel";
        assert!(!run(&root, &uri, local).is_null());
        for import in [
            "crate::Big as Panel",
            "crate::nested::Card as Panel",
            "crate::Link as Panel",
            "crate::alias::Card as Panel",
            "external::Card as Panel",
            "crate::Card as Panel; use other::Panel",
            "crate::*",
        ] {
            assert!(run(&root, &uri, import).is_null(), "{import}");
        }
        for bad in ["", "file://host/", &format!("{root}/src")] {
            assert!(run(bad, &uri, local).is_null());
        }
        for bad in ["alias/App", "%2e%2e/src/App", "%2FApp"] {
            assert!(run(&root, &format!("{root}/src/{bad}.rui"), local).is_null());
        }
    }
}
