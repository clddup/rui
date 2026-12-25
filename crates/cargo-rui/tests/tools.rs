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

const INPUT: &str = "fn One() -> View { return (\n  <div>\r\n<text>\"𐐀汉\"</text>\n  </div>\n); }";
const EXPECTED: &str = "fn One() -> View { return (\n        <div>\r\n            <text>\"𐐀汉\"</text>\n        </div>\n); }";

#[test]
fn new_preserves_the_package_name_and_selects_the_toolchain_locally() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("My_App-2");
    let output = cli("new")
        .current_dir(dir.path())
        .arg("My_App-2")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let instructions = String::from_utf8(output.stdout).unwrap();
    assert!(instructions.lines().any(|line| line == "cargo run"));
    assert!(instructions.contains("cargo build --release"));
    assert!(!instructions.contains("cargo +"));
    assert_eq!(
        fs::read(dest.join("rust-toolchain.toml")).unwrap(),
        fs::read("../../rust-toolchain.toml").unwrap()
    );
    let doc: toml::Table = fs::read_to_string(dest.join("Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(doc["package"]["name"].as_str(), Some("My_App-2"));
    let embedded = cfg!(feature = "embedded-source") && !cfg!(feature = "local-source");
    if embedded {
        assert_eq!(doc["workspace"]["exclude"][0].as_str(), Some("vendor/rui"));
        let kit = dest.join("vendor/rui/crates/rui-kit");
        assert!(kit.join("LICENSE-Lucide").is_file());
        assert!(kit.join("src/forms/TextField.rui").is_file());
        assert!(!kit.join("tests").exists());
        assert!(!dest.join("vendor/rui/crates/cargo-rui").exists());
    } else {
        assert!(doc["workspace"].as_table().unwrap().is_empty());
    }
    let sdk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap();
    for (section, name) in [
        ("dependencies", "rui"),
        ("dependencies", "rui-kit"),
        ("build-dependencies", "rui-build"),
    ] {
        let spec = &doc[section][name];
        assert!(spec.get("workspace").is_none());
        assert_eq!(
            spec["version"].as_str().unwrap(),
            concat!("=", env!("CARGO_PKG_VERSION"))
        );
        if cfg!(feature = "local-source") {
            assert_eq!(
                std::path::Path::new(spec["path"].as_str().unwrap()),
                sdk.join(name)
            );
        } else if embedded {
            assert_eq!(
                spec["path"].as_str().unwrap(),
                format!("vendor/rui/crates/{name}")
            );
            assert!(spec.get("git").is_none());
        } else {
            assert!(spec.get("path").is_none());
            assert_eq!(spec["git"].as_str(), Some("https://github.com/clddup/rui"));
            assert_eq!(
                spec["tag"].as_str().unwrap(),
                concat!("v", env!("CARGO_PKG_VERSION"))
            );
        }
    }
    assert!(
        doc["package"]
            .get("metadata")
            .and_then(|m| m.get("rui"))
            .is_none()
    );
    assert_eq!(
        dest.join("Cargo.lock").exists(),
        cfg!(feature = "local-source") || embedded
    );
    let app = rui_contract::manifest::AppConfig::load(&dest).unwrap();
    assert_eq!(app.identifier.as_deref(), Some("org.example.my-app-2"));
    assert_eq!(app.name, None);
    assert_eq!(app.icon, None);
}

#[test]
fn fmt_keeps_keyed_text_and_nesting_after_two_passes() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("One.rui");
    let input = INPUT
        .replace("<text>", "{#key id}\n<text>")
        .replace("</text>", "</text>\n{/key}");
    let expected = EXPECTED
        .replace("<text>", "{#key id}\n                <text>")
        .replace("</text>", "</text>\n            {/key}");
    fs::write(&file, input).unwrap();
    for _ in 0..2 {
        assert!(cli("fmt").arg(&file).status().unwrap().success());
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
    }
}

#[test]
fn fmt_checks_batches_without_writing_invalid_input_or_changing_text() {
    let dir = tempfile::tempdir().unwrap();
    let one = dir.path().join("One.rui");
    let two = dir.path().join("Two.rui");
    fs::write(&one, INPUT).unwrap();
    let broken = "fn Two() -> View { return (<div>\n</wrong>); }";
    fs::write(&two, broken).unwrap();
    let rejected = cli("fmt").arg(&one).arg(&two).output().unwrap();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("Two.rui:2:3"));
    assert_eq!(fs::read_to_string(&one).unwrap(), INPUT);
    assert_eq!(fs::read_to_string(&two).unwrap(), broken);
    fs::write(&two, INPUT).unwrap();
    let mismatch = cli("fmt").arg(&two).output().unwrap();
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("Two.rui:1:4"));
    assert_eq!(fs::read_to_string(&two).unwrap(), INPUT);

    let rust = "  fn marker() { let s = \"return (<fake/>);\"; }\r\nfn Two() -> View {\n\tlet x: Vec<u32> = vec![]; // 𐐀汉\n  return (\n";
    let end = "   );\n }\n  const Y: bool = 1 < 2;\n";
    let raw = "alpha >\n    beta /* kept\n   exactly */\n  gamma / >";
    let attr = "label={format!(\n  \"中\\n{}\",\n     4)}";
    let literal = "r#\"first\n<div>\n    {/if}\n\"#";
    let expr = "{if a < b {\n  foo(\"</div>\")\n} else { y }}";
    let comments = " // <ignore/>\r\n  /* <tag>\n  </tag> */\n";
    let source = format!(
        "{rust}\t<div>  \n{comments}{{#provide theme}}\n{{#if yes}}\n<text\n{attr}>\n{raw}\n</text>\n{{:else}}\n{{#each rows as row (row.id)}}\n{literal}\n{expr}\n{{/each}}\n{{/if}}\n{{/provide}}\n </div>\n{end}"
    );
    let expected = format!(
        "{rust}        <div>  \n{comments}            {{#provide theme}}\n                {{#if yes}}\n                    <text\n                        {attr}>\n                        {raw}\n                    </text>\n                {{:else}}\n                    {{#each rows as row (row.id)}}\n                        {literal}\n                        {expr}\n                    {{/each}}\n                {{/if}}\n            {{/provide}}\n        </div>\n{end}"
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
    let broken = "fn One() -> View { return (<div>\r\n<text>\"𐐀汉\"</wrong>\n</div>); }";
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
    assert_eq!(edit["range"]["end"], json!({"line":4,"character":4}));
    assert_eq!(replies[5]["params"], json!({"uri":uri,"diagnostics":[]}));
    assert_eq!(replies[6]["result"], Value::Null);
    assert_eq!(replies[7]["error"]["code"], -32601);
    assert_eq!(replies[8], json!({"jsonrpc":"2.0","id":5,"result":null}));
}

#[test]
fn lsp_completes_unfinished_tags_with_imports_and_locates_symbols() {
    let uri = if cfg!(windows) {
        "file:///C:/src/App.rui"
    } else {
        "file:///src/App.rui"
    };
    let rust = "use kit::{Form as Panel, nested::Badge, lower}; const S: &str = \"<NotATag/>\"; struct State; fn App() -> View { let title: &str = S; return (\n";
    let prefix = format!("{rust}<div>\"𐐀汉\"<");
    let completion = |id, character| json!({"jsonrpc":"2.0","id":id,"method":"textDocument/completion","params":{"textDocument":{"uri":uri},"position":{"line":1,"character":character}}});
    let replies = lsp(vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":format!("{prefix}Pa")}}}),
        completion(1, 11),
        completion(2, 13),
        json!({"jsonrpc":"2.0","id":5,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":uri}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":format!("{prefix}Panel/></div>); }} fn helper() {{}}")}]}}),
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
    assert!(
        !replies[1]["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(replies[4]["result"][2]["name"], "App");
    assert_eq!(replies[4]["result"][5]["name"], "Pa");
    assert_eq!(replies[5]["params"]["diagnostics"], json!([]));
    let symbols = replies[6]["result"].as_array().unwrap();
    assert_eq!(
        symbols
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["S", "State", "App", "title", "div", "Panel", "helper"]
    );
    assert_eq!(symbols[2]["kind"], 12);
    assert_eq!(symbols[3]["kind"], 13);
    let panel = symbols.iter().find(|s| s["name"] == "Panel").unwrap();
    assert_eq!(
        panel["location"]["range"]["start"],
        json!({"line":1,"character":11})
    );
}

fn complete(source: &str) -> Vec<Value> {
    let uri = "untitled:App.rui";
    let (left, right) = source.split_once('|').unwrap();
    let text = format!("{left}{right}");
    let position = json!({"line":0, "character":left.encode_utf16().count()});
    let replies = lsp(vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"text":text}}}),
        json!({"jsonrpc":"2.0","id":1,"method":"textDocument/completion","params":{"textDocument":{"uri":uri},"position":position}}),
    ]);
    replies[2]["result"].as_array().unwrap().clone()
}

#[test]
fn lsp_completes_key_only_in_directive_headers() {
    for marker in ["{#k|ey state.id}", "{/ke|}"] {
        let items = complete(&format!(
            r#"fn App() -> View {{ return (<div>"中文🙂"{marker}</div>); }}"#
        ));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["label"], "key");
        let edit = &items[0]["textEdit"]["range"];
        let start = r#"fn App() -> View { return (<div>"中文🙂"{#"#.encode_utf16().count();
        assert_eq!(edit["start"]["character"], start);
        assert_eq!(
            edit["end"]["character"],
            start + if marker.contains('#') { 3 } else { 2 }
        );
    }
    for markup in [
        r#"<div>"{#k|}"</div>"#,
        "<A value={#k|}/>",
        "<div>{#key expr|}</div>",
    ] {
        assert!(complete(&format!("fn App() -> View {{ return ({markup}); }}")).is_empty());
    }
}

#[test]
fn lsp_builtin_attributes_follow_the_contract_without_a_workspace() {
    for tag in [
        "div", "text", "button", "scroll", "input", "textarea", "image", "icon",
    ] {
        let items = complete(&format!("fn App() -> View {{ return (<{tag} |/>); }}"));
        let find = |name: &str| items.iter().find(|item| item["label"] == name);
        assert!(find("class").is_some() && find("style").is_some(), "{tag}");
        assert!(find("children").is_none(), "{tag}");
        if tag == "image" {
            assert_eq!(
                find("src").unwrap()["detail"],
                "required: embedded asset key or rui::Image"
            );
            assert!(find("fit").is_some() && find("alt").is_some());
        }
        if tag == "icon" {
            assert_eq!(find("path").unwrap()["detail"], "required text");
            assert!(find("color").is_some() && find("size").is_some());
        }
        assert_eq!(
            find("onClick").is_some(),
            matches!(tag, "div" | "text" | "button")
        );
        if matches!(tag, "input" | "textarea") {
            assert_eq!(find("value").unwrap()["detail"], "required text");
            assert!(find("ownedValue").is_some());
            for supplied in ["value", "ownedValue"] {
                let rest = complete(&format!(
                    r#"fn App() -> View {{ return (<{tag} {supplied}={{props.text}} |/>); }}"#
                ));
                assert!(
                    rest.iter()
                        .all(|i| i["label"] != "value" && i["label"] != "ownedValue")
                );
            }
            assert_eq!(find("onInput").unwrap()["detail"], "required event: String");
            assert_eq!(find("onInput").unwrap()["kind"], 23);
            assert_eq!(find("disabled").unwrap()["detail"], "optional: bool");
        } else {
            assert!(find("onInput").is_none());
        }
        if matches!(tag, "div" | "text") {
            assert_eq!(
                find("onCommand").unwrap()["detail"],
                "optional event: rui::Command"
            );
        }
    }

    let before = r#"fn App() -> View { return (<input label="𐐀汉" "#;
    let start = before.encode_utf16().count();
    let items = complete(&format!("{before}onI|nput={{State::edit}}/>); }}"));
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0]["textEdit"],
        json!({"newText":"onInput", "range":{
            "start":{"line":0,"character":start}, "end":{"line":0,"character":start + 7}
        }})
    );
    let items = complete(&format!(
        r#"{before}on_input={{f}} class="flex" |onSubmit={{g}}/>); }}"#
    ));
    assert!(items.iter().any(|i| i["label"] == "style"));
    for name in ["onInput", "onSubmit", "class", "label"] {
        assert!(!items.iter().any(|i| i["label"] == name), "{name}");
    }
    for template in [
        "<custom |/>",
        "<div></div |>",
        "<div>/* <input |/> */</div>",
        "<div>{x < input |}</div>",
    ] {
        assert!(complete(&format!("fn App() -> View {{ return ({template}); }}")).is_empty());
    }
}

#[test]
fn lsp_class_completions_edit_one_utf16_token_only_in_static_template_classes() {
    let before = r#"fn App() -> View { return (<button label="𐐀汉" class="flex "#;
    let items = complete(&format!(r#"{before}hover:op|acity-0 gap-2"/>); }}"#));
    let start = before.encode_utf16().count();
    let end = start + "hover:opacity-0".len();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0]["textEdit"],
        json!({"newText":"hover:opacity-50", "range":{"start":{"line":0,"character":start},"end":{"line":0,"character":end}}})
    );
    for tag in ["button", "div"] {
        let items = complete(&format!(
            r#"fn App() -> View {{ return (<{tag} class="|"/>); }}"#
        ));
        for name in [
            "cursor-pointer",
            "grid-cols-3",
            "col-span-full",
            "absolute",
            "-left-2",
            "truncate",
            "text-ellipsis-middle",
            "line-clamp-2",
            "overflow-x-hidden",
            "shadow-md",
        ] {
            assert!(items.iter().any(|i| i["label"] == name), "{name}");
        }
        assert_eq!(
            items.iter().any(|i| i["label"] == "hover:opacity-50"),
            tag == "button"
        );
    }
    for source in [
        r#"emit!(<button class="|"/>); fn App() -> View { return (<div/>); }"#,
        r#"fn App() -> View { return (<div>/* <button class="|"/> */</div>); }"#,
        r#"fn App() -> View { return (<button class={"|"}/>); }"#,
        r#"fn App() -> View { return (<button label="|"/>); }"#,
        r#"fn App() -> View { return (<Card class="|"/>); }"#,
    ] {
        assert!(complete(source).is_empty(), "{source}");
    }
}

mod components {
    use super::*;
    use std::{
        fmt::Write,
        path::{Component, Path, Prefix},
    };

    // canonicalize() resolves macOS temp-directory links and adds a verbatim
    // drive prefix on Windows. Clients send an ordinary local file URI.
    fn root_uri(root: &Path) -> String {
        let mut uri = String::from("file://");
        for part in root.components() {
            match part {
                Component::Prefix(prefix) => match prefix.kind() {
                    Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                        write!(uri, "/{}:", char::from(drive)).unwrap();
                    }
                    _ => panic!("expected a local drive"),
                },
                Component::RootDir => (),
                Component::Normal(name) => {
                    uri.push('/');
                    for b in name.to_str().unwrap().bytes() {
                        if b.is_ascii_alphanumeric() || b"-_.~:".contains(&b) {
                            uri.push(char::from(b));
                        } else {
                            write!(uri, "%{b:02X}").unwrap();
                        }
                    }
                }
                _ => panic!("expected a canonical path"),
            }
        }
        uri
    }

    fn open(uri: &str, text: &str) -> Value {
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}})
    }

    fn request(uri: &str, method: &str, character: usize) -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":format!("textDocument/{method}"),"params":{"textDocument":{"uri":uri},"position":{"line":1,"character":character}}})
    }

    #[test]
    fn accepting_completion_replaces_the_whole_name_but_not_adjacent_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        fs::write(root.join("src/Card.rui"), "pub struct Props { pub value: u32, pub on_save: rui::Callback, pub value2: bool } fn Card() -> View { return (<div/>); }").unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        for (input, label, expected) in [
            ("<Ca|rd value={1}/>", "Card", "<Card value={1}/>"),
            ("</Ca|rd>", "Card", "</Card>"),
            ("<Card va|lue={1}/>", "value", "<Card value={1}/>"),
            ("<Card va|value={1}/>", "value", "<Card value={1}/>"),
            ("<Card va|\u{301}lue={1}/>", "value", "<Card value={1}/>"),
            ("<Card |value={1}/>", "onSave", "<Card onSave value={1}/>"),
            ("<Card value|23={true}/>", "value2", "<Card value2={true}/>"),
            ("<Card on|Save={f}/>", "onSave", "<Card onSave={f}/>"),
            ("<Card va|旧𐐀={1}/>", "value", "<Card value={1}/>"),
            (
                "<Card va| onSave={f}/>",
                "value",
                "<Card value onSave={f}/>",
            ),
        ] {
            let prefix = "<div>\"🎨中文\"";
            let cursor = prefix.encode_utf16().count() + input.find('|').unwrap();
            let line = format!("{prefix}{}", input.replace('|', ""));
            let source =
                format!("use crate::Card; fn App() -> View {{ return (\n{line}</div>); }}");
            let replies = lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}}),
                open(&uri, &source),
                request(&uri, "completion", cursor),
            ]);
            let item = replies[2]["result"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["label"] == label)
                .unwrap_or_else(|| panic!("{input}: {replies:?}"));
            let edit = &item["textEdit"];
            let index = |side: &str| {
                assert_eq!(edit["range"][side]["line"], 1);
                edit["range"][side]["character"].as_u64().unwrap() as usize
            };
            let mut updated: Vec<_> = line.encode_utf16().collect();
            updated.splice(
                index("start")..index("end"),
                edit["newText"].as_str().unwrap().encode_utf16(),
            );
            assert_eq!(
                String::from_utf16(&updated).unwrap(),
                format!("{prefix}{expected}"),
                "{input}"
            );
        }
    }

    #[test]
    fn local_imports_follow_modules_overlays_and_utf16_locations() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let package = root.join("示例 app");
        fs::create_dir_all(package.join("src/widgets")).unwrap();
        fs::write(package.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        fs::write(
            package.join("src/Card.rui"),
            "fn Card() -> View { return (<button/>); }",
        )
        .unwrap();
        fs::write(package.join("src/widgets/Card.rui"), "pub struct Props {pub title: String, pub on_sale: bool, pub on_save_now: Option<rui::Callback<u32>>, secret: bool}\r\n/*𐐀*/fn Card() -> View { return (<text/>); }").unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/%E7%A4%BA%E4%BE%8B%20app/src/App.rui");
        #[cfg(windows)]
        let uri = {
            let (drive, rest) = uri
                .strip_prefix("file:///")
                .unwrap()
                .split_once(':')
                .unwrap();
            format!("file:///{}%3A{rest}", drive.to_ascii_lowercase())
        };
        let card = format!("{root}/%E7%A4%BA%E4%BE%8B%20app/src/widgets/Card.rui");
        let overlay = format!("{root}/示例%20app/src/widgets/Card.rui");
        let source = "fn App() -> View { let less = 1 < 2; return (\n<div>\"𐐀\"<Panel title=\"x\" onSaveNow={State::save}></Panel></div>); } use crate::{widgets::Card as Panel};";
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
                &overlay,
                "fn Card() -> View { return (<div/>); } pub struct Props { pub draft: bool }",
            ),
            complete(),
            request(&uri, "definition", 11),
            json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":overlay,"version":2},"contentChanges":[{"text":"fn Card() -> View { return (<broken"}]}}),
            complete(),
            json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":overlay}}}),
            complete(),
            request(&uri, "definition", column("</Panel>") + 3),
            open(&card, "/*𐐀*/fn Wrong() -> View { return (<div/>); }"),
            request(&uri, "definition", 11),
        ]);
        assert_eq!(
            replies[0]["result"]["capabilities"]["definitionProvider"],
            true
        );
        assert_eq!(
            replies[2]["result"],
            json!({"uri":card,"range":{"start":{"line":1,"character":9},"end":{"line":1,"character":13}}})
        );
        assert_eq!(replies[3]["result"]["uri"], card);
        assert_eq!(replies[3]["result"]["range"]["start"]["line"], 0);
        assert_eq!(replies[4]["result"].as_array().unwrap().len(), 1);
        assert_eq!(replies[4]["result"][0]["label"], "on_sale");
        assert_eq!(replies[5]["result"][0]["label"], "onSaveNow");
        assert_eq!(
            replies[5]["result"][0]["textEdit"]["range"]["start"]["character"],
            column("onSaveNow")
        );
        assert_eq!(replies[7]["result"][0]["label"], "draft");
        assert_eq!(replies[8]["result"]["uri"], overlay);
        assert_eq!(replies[10]["result"], json!([]));
        assert_eq!(replies[12]["result"], replies[4]["result"]);
        assert_eq!(replies[13]["result"], replies[2]["result"]);
        let mismatch = &replies[14]["params"]["diagnostics"][0];
        assert!(mismatch["message"].as_str().unwrap().contains("Card.rui"));
        assert_eq!(
            mismatch["range"],
            json!({"start":{"line":0,"character":9},"end":{"line":0,"character":14}})
        );
        assert!(replies[15]["result"].is_null());
    }

    #[test]
    fn hover_completion_and_definition_share_props_docs_defaults_and_event_aliases() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        let card = r#"/// 订单卡片
#[doc = include_str!("not-read.md")]
#[doc = "第二行"]
pub struct Props {
    /// 立即保存
    /*𐐀汉*/pub on_save_now: Option<rui::Callback<u32>>,
    #[doc = "是否在售"]
    #[::r#rui::r#default(true)]
    pub on_sale: bool,
    #[rui::default]
    pub title: Option<String>,
    #[other::default]
    pub count: u32,
    secret: bool,
}
fn Card() -> View { return (<text/>); }"#
            .replace('\n', "\r\n");
        fs::write(root.join("src/Card.rui"), &card).unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let line = r#"<div>"𐐀汉"<Panel onSaveNow={State::save} on_sale={true}></Panel><Panel on_save_now={f}/><Panel /></div>); }"#;
        let source = format!("use crate::Card as Panel; fn App() -> View {{ return (\r\n{line}");
        let col = |s: &str| line.split_once(s).unwrap().0.encode_utf16().count();
        let range = |s: &str, len: usize| json!({"start":{"line":1,"character":col(s)},"end":{"line":1,"character":col(s)+len}});
        let init = json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}});
        let replies = lsp(vec![
            init.clone(),
            open(&uri, &source),
            request(&uri, "completion", col("Panel") + 2),
            request(&uri, "completion", col("/></div>")),
            request(&uri, "hover", col("Panel") + 1),
            request(&uri, "hover", col("Panel>") + 1),
            request(&uri, "hover", col("onSaveNow") + 2),
            request(&uri, "hover", col("on_save_now") + 2),
            request(&uri, "hover", col("on_sale") + 2),
            request(&uri, "definition", col("onSaveNow") + 2),
            request(&uri, "definition", col("on_save_now") + 2),
            request(&uri, "definition", col("on_sale") + 2),
            request(&uri, "hover", col("State::save")),
            request(&uri, "hover", col("𐐀") + 1),
        ]);
        let caps = &replies[0]["result"]["capabilities"];
        assert_eq!(caps["hoverProvider"], true);
        assert_eq!(caps["completionProvider"]["resolveProvider"], true);
        assert_eq!(replies[1]["params"]["diagnostics"], json!([]));
        let tag = &replies[2]["result"][0];
        assert_eq!(tag["label"], "Panel");
        let resolved = lsp(vec![
            init,
            open(&uri, &source),
            json!({"jsonrpc":"2.0","id":2,"method":"completionItem/resolve","params":tag}),
            json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":source.replace("use crate::Card as Panel;", "")}]}}),
            json!({"jsonrpc":"2.0","id":3,"method":"completionItem/resolve","params":tag}),
        ]);
        // A stale suggestion cannot authorize the old target after removing the import.
        assert_eq!(&resolved[4]["result"], tag);
        let panel = &resolved[2]["result"];
        assert_eq!(panel["detail"], "Panel → fn Card() -> View");
        assert_eq!(panel["documentation"], "订单卡片\n第二行");
        assert_eq!(panel["textEdit"], tag["textEdit"]);
        let fields = replies[3]["result"].as_array().unwrap();
        assert_eq!(fields.len(), 4);
        let field = |label: &str| fields.iter().find(|i| i["label"] == label).unwrap();
        let event = field("onSaveNow");
        assert_eq!(event["kind"], 23);
        assert_eq!(
            event["detail"],
            "onSaveNow → on_save_now: Option<rui::Callback<u32>>"
        );
        assert_eq!(event["documentation"], "立即保存");
        let sale = field("on_sale");
        assert_eq!(sale["kind"], 5);
        assert_eq!(sale["detail"], "on_sale: bool #[::r#rui::r#default(true)]");
        assert_eq!(sale["documentation"], "是否在售");
        assert_eq!(
            field("title")["detail"],
            "title: Option<String> #[rui::default]"
        );
        assert_eq!(field("count")["detail"], "count: u32");
        for (reply, item, token, len) in [
            (4, panel, "Panel", 5),
            (5, panel, "Panel>", 5),
            (6, event, "onSaveNow", 9),
            (7, event, "on_save_now", 11),
            (8, sale, "on_sale", 7),
        ] {
            let contents = format!(
                "{}\n\n{}",
                item["detail"].as_str().unwrap(),
                item["documentation"].as_str().unwrap()
            );
            assert_eq!(
                replies[reply]["result"],
                json!({"contents":{"kind":"plaintext","value":contents},"range":range(token, len)})
            );
        }
        assert_eq!(
            replies[9]["result"],
            json!({"uri":format!("{root}/src/Card.rui"),"range":{"start":{"line":5,"character":15},"end":{"line":5,"character":26}}})
        );
        assert_eq!(replies[10]["result"], replies[9]["result"]);
        assert_eq!(
            replies[11]["result"]["range"]["start"],
            json!({"line":8,"character":8})
        );
        assert_eq!(replies[12]["result"], Value::Null);
        assert_eq!(replies[13]["error"]["code"], -32602);
    }

    #[test]
    fn event_aliases_round_trip_to_the_compiler_field_regardless_of_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        fs::create_dir(path.join("src")).unwrap();
        fs::write(path.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        let root = root_uri(&path);
        let uri = format!("{root}/src/App.rui");
        let line = "<div><Card onSave={f} on_ß={g}/><Card /></div>); }";
        let source = format!("use crate::Card; fn App() -> View {{ return (\n{line}");
        let col = |s: &str| line.split_once(s).unwrap().0.encode_utf16().count();
        for (fields, target) in [
            ("pub onSave: bool,\npub on_save: rui::Callback,", 2),
            ("pub on_save: rui::Callback,\npub onSave: bool,", 1),
        ] {
            let card = format!(
                "pub struct Props {{\n{fields}\npub on_ß: rui::Callback, pub r#type: String }} fn Card() -> View {{return (<div/>);}}"
            );
            fs::write(path.join("src/Card.rui"), card).unwrap();
            let replies = lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}}),
                open(&uri, &source),
                request(&uri, "completion", col("/></div>")),
                request(&uri, "hover", col("onSave")),
                request(&uri, "definition", col("onSave")),
                request(&uri, "definition", col("on_ß")),
            ]);
            let fields = replies[2]["result"].as_array().unwrap();
            assert_eq!(
                fields.iter().map(|f| &f["label"]).collect::<Vec<_>>(),
                ["onSave", "on_ß"]
            );
            assert_eq!(fields[0]["detail"], "onSave → on_save: rui::Callback");
            assert_eq!(
                replies[3]["result"]["contents"]["value"],
                fields[0]["detail"]
            );
            assert_eq!(replies[4]["result"]["range"]["start"]["line"], target);
            assert_eq!(replies[5]["result"]["range"]["start"]["line"], 3);
        }
    }

    #[test]
    fn hover_and_completion_follow_unsaved_target_edits_and_close() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        let saved = "pub struct Props { pub title: String } fn Card() -> View { return (<div/>); }";
        fs::write(root.join("src/Card.rui"), saved).unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let card = format!("{root}/src/Card.rui");
        let source = "use crate::Card; fn App() -> View { return (\n<Card title={value}/>); }";
        let changed = "/// 草稿\npub struct Props { /// 标题\n#[rui::default] pub title: Option<String> } fn Card() -> View { return (<div/>); }";
        let change = |version: u32, text: &str| json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":card,"version":version},"contentChanges":[{"text":text}]}});
        let hover = || request(&uri, "hover", 7);
        let replies = lsp(vec![
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}}),
            open(&uri, source),
            open(&card, saved),
            hover(),
            change(2, changed),
            hover(),
            request(&uri, "completion", 7),
            request(&uri, "definition", 7),
            request(&uri, "hover", 2),
            change(3, "fn Card() -> View {"),
            hover(),
            json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":card}}}),
            hover(),
        ]);
        assert_eq!(replies[3]["result"]["contents"]["value"], "title: String");
        let detail = "title: Option<String> #[rui::default]";
        assert_eq!(
            replies[5]["result"]["contents"]["value"],
            format!("{detail}\n\n标题")
        );
        assert_eq!(replies[6]["result"][0]["detail"], detail);
        assert_eq!(replies[6]["result"][0]["documentation"], "标题");
        assert_eq!(replies[7]["result"]["range"]["start"]["line"], 2);
        assert_eq!(
            replies[8]["result"]["contents"]["value"],
            "fn Card() -> View\n\n草稿"
        );
        assert_eq!(replies[10]["result"], Value::Null);
        assert_eq!(replies[12]["result"], replies[3]["result"]);
    }

    #[test]
    fn damaged_defaults_preserve_visible_siblings_and_component_docs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let card = format!("{root}/src/Card.rui");
        let replies = lsp(vec![
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}}),
            open(
                &uri,
                "use crate::Card; fn App()->View { return (\n<Card />); }",
            ),
            open(
                &card,
                "/// 卡片\npub struct r#Props { #[rui::default] #[::r#rui::default] pub broken: bool, #[rui::default()] private: u8, pub r#title: String } fn Card()->View { return (<div/>); }",
            ),
            request(&uri, "completion", 6),
            request(&uri, "hover", 2),
        ]);
        assert!(
            replies[2]["params"]["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains("expected one")
        );
        let fields = replies[3]["result"].as_array().unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0]["label"], "title");
        assert!(
            replies[4]["result"]["contents"]["value"]
                .as_str()
                .unwrap()
                .contains("卡片")
        );
    }

    #[test]
    fn unfinished_attributes_ignore_comments_rust_and_already_used_fields() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        fs::write(root.join("src/Card.rui"), "pub struct Props { pub title: String, pub on_click: rui::Callback, pub active: bool } fn Card() -> View { return (<text/>); }").unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let complete = |line: &str| {
            let (before, after) = line.split_once('|').unwrap();
            let text = format!("use crate::Card; fn App() -> View {{\n{before}{after}");
            let replies = lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}}),
                open(&uri, &text),
                request(&uri, "completion", before.encode_utf16().count()),
            ]);
            replies[2]["result"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["label"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            complete("return (<Card title=\"𐐀\" | on_click={f}); }"),
            ["active"]
        );
        assert_eq!(complete("return (<Card title=\"𐐀\" on|"), ["onClick"]);
        assert_eq!(complete("return (<Card on_c|"), ["on_click"]);
        assert_eq!(
            complete("return (<Card | // title=\"x\"\n/>); }"),
            ["active", "onClick", "title"]
        );
        for line in [
            "return (<Card // |",
            "return (<Card /* | */ />); }",
            "return (<text>\"<Card |\"</text>); }",
            "return (<text>{a <| b}</text>); }",
            "let a = 1 <| 2; return (<div/>); }",
            "let s = r#\"return (<Card |)\"#; return (<div/>); }",
            "log!(<Card |); return (<div/>); }",
        ] {
            assert!(complete(line).is_empty(), "{line}");
        }
    }

    // The document is not saved to disk. Always issue completion against a
    // changed buffer, not the text supplied by didOpen.
    fn asset_completion(root: &str, uri: &str, source: &str) -> Value {
        let (left, right) = source.split_once('|').unwrap();
        let pos = left.split_once('\n').unwrap().1.encode_utf16().count();
        let replies = lsp(vec![
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":root}}),
            open(uri, "fn App() -> View { return (<div/>); }"),
            json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":format!("{left}{right}")}]}}),
            request(uri, "completion", pos),
        ]);
        replies[3]["result"].clone()
    }

    #[test]
    fn asset_completion_replaces_the_full_utf16_key_and_filters_media_tags() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let assets = root.join("src/assets");
        fs::create_dir_all(assets.join("图标")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        let key = "图标/𐐀 新.SvG";
        for file in [key, "other.svg", "图标/photo.PNG", "ignored.gif"] {
            fs::write(assets.join(file), b"").unwrap();
        }
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let complete = |source: &str| asset_completion(&root, &uri, source);
        let before = r#"<div>"𐐀汉"<Icon path={rui::asset!(""#;
        let source =
            format!("fn App() -> View {{ return (\r\n{before}图标/𐐀|旧.svg\")}}/></div>); }}");
        let start = before.encode_utf16().count();
        let end = start + "图标/𐐀旧.svg".encode_utf16().count();
        assert_eq!(
            complete(&source),
            json!([{"label":key,"kind":17,"textEdit":{"newText":key,"range":{"start":{"line":1,"character":start},"end":{"line":1,"character":end}}}}])
        );
        let expr = |value: &str| {
            complete(&format!(
                "fn App() -> View {{\nlet path = {value}; return (<div/>); }}"
            ))
        };
        let all = expr(r#"rui::asset!("|",)"#);
        assert_eq!(all.as_array().unwrap().len(), 3);
        assert_eq!(all[0]["label"], "other.svg");
        assert_eq!(all[1]["label"], "图标/photo.PNG");
        assert_eq!(all[2]["label"], key);
        assert_eq!(expr(r#"rui::asset!("图标/|")"#)[1]["label"], key);
        let media = |tag: &str| complete(&format!("fn App() -> View {{\nreturn ({tag}); }}"));
        let photo = media(r#"<image src="|"/>"#);
        assert_eq!(photo.as_array().unwrap().len(), 1);
        assert_eq!(photo[0]["label"], "图标/photo.PNG");
        let svg = media(r#"<icon path="图标/|"/>"#);
        assert_eq!(svg.as_array().unwrap().len(), 1);
        assert_eq!(svg[0]["label"], key);
        let fit = media(r#"<image src="a.jpg" fit="cov|"/>"#);
        assert_eq!(fit[0]["label"], "cover");
        for value in [
            r#"asset!("|")"#,
            r#"kit::rui::asset!("|")"#,
            r#"rui::assets!("|")"#,
            r#"rui::asset!("|", other)"#,
            r#"rui::asset!(b"|")"#,
            r##"rui::asset!(r#"|"#)"##,
            r#"rui::asset!("|\x61")"#,
            r#"rui::asset!("|../other.svg")"#,
            r#"rui::asset!("|/root.svg")"#,
            r#"rui::asset!("|C:/x.svg")"#,
            r#"rui::asset!("|图标//x.svg")"#,
            r#"rui::asset!("|NUL.svg")"#,
            r#"stringify!(rui::asset!("|"))"#,
            r#"/* rui::asset!("|") */ 1"#,
            r##"r#"rui::asset!("|")"#"##,
        ] {
            assert_eq!(expr(value), json!([]), "{value}");
        }
    }

    #[test]
    fn asset_completion_rejects_missing_unauthorized_invalid_and_linked_trees() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let assets = root.join("src/assets");
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let source = "fn App() -> View { return (\n<Icon path={rui::asset!(\"|\")}/>); }";
        let complete = || asset_completion(&root, &uri, source);
        assert_eq!(complete(), json!([]));
        fs::create_dir(&assets).unwrap();
        fs::write(assets.join("a.svg"), "").unwrap();
        assert_eq!(complete()[0]["label"], "a.svg");
        assert_eq!(asset_completion("", &uri, source), json!([]));
        assert_eq!(
            asset_completion(&root, &format!("{root}/src/%2e%2e/src/App.rui"), source),
            json!([])
        );
        fs::write(assets.join("Cargo.toml"), "[package]").unwrap();
        assert_eq!(complete(), json!([]));
        fs::remove_file(assets.join("Cargo.toml")).unwrap();
        // Unicode uppercasing collides even on case-insensitive volumes where
        // creating two ASCII case variants may just overwrite the first.
        for name in ["straße.svg", "STRASSE.SVG"] {
            fs::write(assets.join(name), "").unwrap();
        }
        if fs::read_dir(&assets).unwrap().count() == 3 {
            assert_eq!(complete(), json!([]));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::remove_dir_all(&assets).unwrap();
            fs::create_dir(&assets).unwrap();
            fs::write(assets.join("a.svg"), "").unwrap();
            fs::write(assets.join("NUL.svg"), "").unwrap();
            assert_eq!(complete(), json!([]));
            fs::remove_file(assets.join("NUL.svg")).unwrap();
            let outside = dir.path().join("outside");
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("secret.svg"), "").unwrap();
            symlink(&outside, assets.join("link")).unwrap();
            assert_eq!(complete(), json!([]));
            fs::remove_dir_all(&assets).unwrap();
            symlink(outside, &assets).unwrap();
            assert_eq!(complete(), json!([]));
        }
    }

    #[test]
    fn generated_projects_use_static_kit_interfaces_without_source_locations() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for project in ["default", "local"] {
            let mut new = cli("new");
            new.current_dir(&root).arg(project);
            if project == "local" {
                new.arg("--rui-path").arg(&checkout);
            }
            let output = new.output().unwrap();
            assert!(output.status.success(), "{output:?}");
            let app = root.join(project);
            let workspace = root_uri(&app);
            let uri = format!("{workspace}/src/App.rui");
            fs::create_dir_all(app.join("src/assets")).unwrap();
            fs::write(app.join("src/assets/logo.svg"), b"").unwrap();
            fs::write(app.join("src/assets/logo.jpg"), b"").unwrap();
            for (widget, expected) in [
                ("Drawer", &["open", "title", "onDismiss"][..]),
                (
                    "VirtualList::Projected",
                    &["row", "row_height", "source", "onSelect", "onAction"],
                ),
                (
                    "DataGrid",
                    &["header_part", "cell_part", "onResize", "single"],
                ),
                ("ColorPicker", &["label", "value", "disabled", "onChange"]),
                (
                    "SearchField",
                    &["value", "clear_label", "onInput", "onSubmit"],
                ),
            ] {
                let source = format!(
                    "use rui_kit::{widget} as Control; fn App()->View{{return (\n<Control |/>);}}"
                );
                let items = asset_completion(&workspace, &uri, &source);
                for field in expected {
                    assert!(
                        items
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|item| item["label"] == *field),
                        "{project} {widget} missing {field}: {items}"
                    );
                }
            }
            for (package, widget, fields) in [
                (
                    "rui",
                    "TextEditor",
                    &["handle", "onInput", "onEscape", "frame"][..],
                ),
                ("rui", "Region", &["effect", "onLayout", "onDrag", "onKey"]),
                (
                    "rui",
                    "Layer",
                    &["trigger", "mode", "onKey", "onOpenChange"],
                ),
                ("rui", "Surface", &["semantics", "paint", "onClick"]),
                ("rui", "Scroll", &["horizontal", "inset", "reveal"]),
                ("rui", "Modal", &["open", "backdrop", "onDismiss"]),
                ("rui", "Outlet", &["part", "data"]),
                ("rui_kit", "TreeViewport", &["items", "colors", "onChange"]),
                ("rui_kit", "TableViewport", &["list", "heading", "onSort"]),
            ] {
                let source = format!(
                    "use {package}::primitives::{widget} as Control; fn App()->View{{return (\n<Control |/>);}}"
                );
                let items = asset_completion(&workspace, &uri, &source);
                for field in fields {
                    assert!(
                        items
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|item| item["label"] == *field),
                        "{widget}: missing {field} in {items}"
                    );
                }
            }
            for package in ["rui", "rui_kit"] {
                let prefix = format!("use {package}::Icon as Glyph; fn App()->View{{return (\n");
                let complete =
                    |tag: &str| asset_completion(&workspace, &uri, &format!("{prefix}{tag});}}"));
                let keys = complete(r#"<Glyph path="|"/>"#);
                assert_eq!(keys.as_array().unwrap().len(), 1);
                assert_eq!(keys[0]["label"], "logo.svg");
                let props = complete("<Glyph |/>");
                let is_kit = package == "rui_kit";
                assert_eq!(
                    props
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|i| i["label"] == "name"),
                    is_kit
                );
                if is_kit {
                    let names = complete(r#"<Glyph name="rui:sear|ch"/>"#);
                    let search = names
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|i| i["label"] == "rui:search")
                        .unwrap();
                    assert_eq!(search["textEdit"]["newText"], "rui:search");
                    assert!(search.get("documentation").is_none());
                    let line = r#"<Glyph label="🔎" name="rui:search"/>);}"#;
                    let pos = line.split_once("rui:").unwrap().0.encode_utf16().count();
                    let source = format!("{prefix}{line}");
                    let replies = lsp(vec![
                        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":workspace}}),
                        open(&uri, &source),
                        request(&uri, "hover", pos + 4),
                        json!({"jsonrpc":"2.0","id":2,"method":"completionItem/resolve","params":search}),
                        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":source.replace("search", "searhc")} ]}}),
                        request(&uri, "hover", pos + 4),
                        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":3},"contentChanges":[{"text":source.replace("rui_kit", "crate").replace("search", "searhc")} ]}}),
                    ]);
                    assert_eq!(replies[1]["params"]["diagnostics"], json!([]));
                    let hover = &replies[2]["result"];
                    assert_eq!(hover["contents"], replies[3]["result"]["documentation"]);
                    assert!(
                        hover["contents"]["value"]
                            .as_str()
                            .unwrap()
                            .contains("data:image/png;base64,iVBOR")
                    );
                    let error = &replies[4]["params"]["diagnostics"][0];
                    assert_eq!(error["source"], "rui-kit");
                    assert_eq!(error["range"], hover["range"]);
                    assert_eq!(error["range"]["start"]["character"], pos - 1);
                    assert_eq!(error["range"]["end"]["character"], pos + 11);
                    assert!(replies[5]["result"].is_null());
                    assert_eq!(replies[6]["params"]["diagnostics"], json!([]));
                    assert!(
                        !complete(r#"<Glyph name="rui:search" |/>"#)
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|i| i["label"] == "path")
                    );
                }
                assert!(
                    props
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|item| item["label"] == "color")
                );
            }
            let line = r#"<div>"𐐀汉"<Action label="ok" /><Checkbox checked={true} /><TextField /><Switch onChange={state} /><EmptyState /></div>);}"#;
            let source = format!(
                "use rui_kit::{{Button as Action, Checkbox, Switch, TextField, EmptyState}}; fn App()->View{{return (\n{line}"
            );
            let col = |s: &str| line.split_once(s).unwrap().0.encode_utf16().count();
            let replies = lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":workspace}}),
                open(&uri, &source),
                request(&uri, "hover", col("Action")),
                request(&uri, "completion", col(" /><Checkbox") + 1),
                request(&uri, "completion", col(" /><TextField") + 1),
                request(&uri, "completion", col(" /><Switch") + 1),
                request(&uri, "hover", col("onChange")),
                request(&uri, "hover", col("EmptyState")),
                request(&uri, "definition", col("Action")),
                request(&uri, "definition", col("onChange")),
                json!({"jsonrpc":"2.0","id":2,"method":"completionItem/resolve","params":{"label":"Action","data":{"uri":uri}}}),
            ]);
            let detail = format!("Action → rui-kit {} · Button", env!("CARGO_PKG_VERSION"));
            assert_eq!(replies[2]["result"]["contents"]["value"], detail);
            assert_eq!(replies[10]["result"]["detail"], detail);
            let fields = |index: usize| replies[index]["result"].as_array().unwrap();
            let field = |index, name: &str| fields(index).iter().find(|i| i["label"] == name);
            assert!(field(3, "label").is_none());
            assert_eq!(field(3, "onClick").unwrap()["kind"], 23);
            assert!(field(4, "checked").is_none());
            assert_eq!(
                field(4, "indeterminate").unwrap()["detail"],
                "indeterminate: bool #[rui::default]"
            );
            assert_eq!(
                field(5, "onSubmit").unwrap()["detail"],
                "onSubmit → on_submit: Option<rui::Callback> #[rui::optional]"
            );
            assert_eq!(
                field(5, "value").unwrap()["detail"],
                "value: String #[rui::text]"
            );
            assert_eq!(
                replies[6]["result"]["contents"]["value"],
                "onChange → on_change: Callback<bool>"
            );
            assert!(
                replies[7]["result"]["contents"]["value"]
                    .as_str()
                    .unwrap()
                    .contains("An empty collection")
            );
            assert!(replies[8]["result"].is_null());
            assert!(replies[9]["result"].is_null());
        }
    }

    #[test]
    fn kit_metadata_checks_source_and_never_overrides_relative_dependencies() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let app = root.join("app");
        fs::create_dir_all(app.join("src")).unwrap();
        let workspace = root_uri(&root);
        let uri = format!("{workspace}/app/src/App.rui");
        let run = |spec: &str| {
            fs::write(
                app.join("Cargo.toml"),
                format!("[package]\nname='app'\n[dependencies]\nui={{package='rui-kit',{spec}}}"),
            )
            .unwrap();
            lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":workspace}}),
                open(
                    &uri,
                    "use ui::Button; fn App()->View{return (\n<Button />);}",
                ),
                request(&uri, "hover", 2),
                request(&uri, "completion", 8),
                request(&uri, "definition", 2),
            ])
        };
        let version = env!("CARGO_PKG_VERSION");
        let git =
            format!("git='https://github.com/clddup/rui',tag='v{version}',version='={version}'");
        assert!(
            run(&git)[2]["result"]["contents"]["value"]
                .as_str()
                .unwrap()
                .contains("rui-kit")
        );
        let relative = format!("path='../kit',version='={version}'");
        for spec in [
            relative.clone(),
            git.replace("clddup", "other"),
            git.replace("tag='v", "tag='other-"),
            git.replace("version='=", "version='^"),
            format!("{git},optional=true"),
            format!("{git},rev='deadbeef'"),
            format!("{git},path='../kit'"),
            format!("version='={version}'"),
        ] {
            let result = run(&spec);
            assert!(result[2]["result"].is_null(), "{spec}");
            assert_eq!(result[3]["result"], json!([]), "{spec}");
            assert!(result[4]["result"].is_null());
        }
        let kit = root.join("kit");
        fs::create_dir_all(kit.join("src")).unwrap();
        fs::write(kit.join("Cargo.toml"), "[package]\nname='rui-kit'").unwrap();
        fs::write(kit.join("src/lib.rs"), "rui::components!();").unwrap();
        fs::write(
            kit.join("src/Button.rui"),
            "pub struct Props { pub custom: bool } fn Button()->View{return (<div/>);}",
        )
        .unwrap();
        let result = run(&relative);
        assert_eq!(result[3]["result"][0]["label"], "custom");
        assert_eq!(
            result[4]["result"]["uri"],
            format!("{workspace}/kit/src/Button.rui")
        );
    }

    #[test]
    fn direct_path_dependencies_follow_explicit_exports_and_public_props_only() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let app = root.join("app");
        let kit = root.join("kit");
        fs::create_dir_all(app.join("src")).unwrap();
        fs::create_dir_all(kit.join("src/widgets")).unwrap();
        let manifest =
            "[package]\nname='demo'\n[dependencies]\nui-kit={path='../kit',package='widget-lib'}";
        fs::write(app.join("Cargo.toml"), manifest).unwrap();
        fs::write(kit.join("Cargo.toml"), "[package]\nname='widget-lib'").unwrap();
        let wrapper =
            "mod templates {rui::components!();} pub use templates::{widgets::Card as Badge};";
        let lib = kit.join("src/lib.rs");
        fs::write(&lib, wrapper).unwrap();
        let text = "pub struct Props {pub title:String, pub(crate) secret:bool} fn Card()->View{return (<div/>);}";
        fs::write(kit.join("src/widgets/Card.rui"), text).unwrap();
        let workspace = root_uri(&root);
        let app_uri = format!("{workspace}/app/src/App.rui");
        let card = format!("{workspace}/kit/src/widgets/Card.rui");
        let run = |authorized: &str, import: &str| {
            let source = format!(
                "use {import} as Panel; fn App()->View{{return (\n<Panel title={{v}} secret={{true}}/>);}}"
            );
            lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":authorized}}),
                open(&app_uri, &source),
                request(&app_uri, "definition", 2),
                request(&app_uri, "hover", 8),
                request(&app_uri, "definition", 18),
                open(&card, &text.replace("title:String", "title:usize")),
                request(&app_uri, "hover", 8),
                request(&app_uri, "definition", 8),
            ])
        };
        let import = "ui_kit::Badge";
        let replies = run(&workspace, import);
        assert_eq!(replies[2]["result"]["uri"], card);
        assert!(replies[3]["result"].to_string().contains("title: String"));
        assert_eq!(replies[4]["result"], Value::Null);
        assert!(replies[6]["result"].to_string().contains("title: usize"));
        assert_eq!(replies[7]["result"]["uri"], card);
        let denied = |root: &str, path: &str| {
            let responses = run(root, path);
            for i in [2, 3, 4, 6, 7] {
                assert!(responses[i]["result"].is_null(), "{path}: {}", responses[i]);
            }
        };
        denied(&root_uri(&app), import);
        denied(&workspace, "crate::local as ui_kit; use ui_kit::Badge");
        denied(&workspace, "crate::local; mod ui_kit {} use ui_kit::Badge");
        denied(&workspace, "widget_lib::Badge");
        denied(&workspace, "ui_kit::templates::widgets::Card");
        denied(&workspace, "ui_kit::widgets::Card");
        // Inherited paths are relative to the Cargo workspace, not the member.
        let inherited = "[package]\nname='demo'\n[dependencies]\nui-kit.workspace=true";
        let shared = "[workspace]\nmembers=['a*','kit']\n[workspace.dependencies]\nui-kit={path='kit',package='widget-lib'}";
        let parent = root.join("Cargo.toml");
        fs::write(app.join("Cargo.toml"), inherited).unwrap();
        fs::write(&parent, shared).unwrap();
        let replies = run(&workspace, import);
        assert_eq!(replies[2]["result"]["uri"], card);
        assert!(replies[3]["result"].to_string().contains("title: String"));
        denied(&root_uri(&app), import);
        for invalid in [
            shared.replace("'a*'", "'other'"),
            shared.replace("[workspace]", "[workspace]\nexclude=['app']"),
            shared.replace("path='kit'", "path='../kit'"),
            shared.replace("path='kit'", "git='https://example.invalid/kit'"),
        ] {
            fs::write(&parent, invalid).unwrap();
            denied(&workspace, import);
        }
        fs::write(&parent, shared).unwrap();
        for invalid in [
            format!("{inherited}\nui-kit.optional=true"),
            format!("{inherited}\nui-kit.path='../kit'"),
            format!("{inherited}\n[workspace]"),
        ] {
            fs::write(app.join("Cargo.toml"), invalid).unwrap();
            denied(&workspace, import);
        }
        fs::write(app.join("Cargo.toml"), manifest).unwrap();
        for code in [
            wrapper.replace("pub use", "#[cfg(unix)] pub use"),
            format!("{wrapper} pub use templates::Other as Badge;"),
            wrapper.replace("pub use", "use"),
            wrapper.replace("rui::components!();", "pub mod widgets;"),
            wrapper.replace(
                "pub use templates::{widgets::Card as Badge};",
                "pub use templates::*;",
            ),
        ] {
            fs::write(&lib, code).unwrap();
            denied(&workspace, import);
        }
        fs::write(&lib, "rui::components!();").unwrap();
        let direct = "ui_kit::widgets::Card";
        assert_eq!(run(&workspace, direct)[2]["result"]["uri"], card);
        let nested = root.join("outer/kit");
        fs::create_dir_all(nested.join("src/widgets")).unwrap();
        fs::write(root.join("outer/Cargo.toml"), "[package]\nname='outer'").unwrap();
        fs::write(nested.join("Cargo.toml"), "[package]\nname='widget-lib'").unwrap();
        fs::write(nested.join("src/lib.rs"), "rui::components!();").unwrap();
        fs::write(nested.join("src/widgets/Card.rui"), text).unwrap();
        for invalid in [
            manifest.replace("widget-lib", "unrelated"),
            manifest.replace("[dependencies]", "[dev-dependencies]"),
            manifest.replace("[dependencies]", "[target.'cfg(unix)'.dependencies]"),
            format!("{manifest}\nui_kit={{path='../kit'}}"),
            manifest.replace("../kit", "../kit/src/.."),
            manifest.replace("../kit", "../outer/kit"),
            manifest.replace("../kit", "/kit"),
        ] {
            fs::write(app.join("Cargo.toml"), invalid).unwrap();
            denied(&workspace, direct);
        }
        #[cfg(windows)]
        {
            let link = root.join("junction");
            let result = std::process::Command::new("cmd")
                .args(["/D", "/C", "mklink", "/J", "junction", "kit"])
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            fs::write(
                app.join("Cargo.toml"),
                manifest.replace("../kit", "../junction"),
            )
            .unwrap();
            denied(&workspace, direct);
            fs::remove_dir(link).unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&kit, root.join("alias")).unwrap();
            fs::write(
                app.join("Cargo.toml"),
                manifest.replace("../kit", "../alias"),
            )
            .unwrap();
            denied(&workspace, direct);
        }
    }

    #[test]
    fn rejects_unauthorized_ambiguous_nested_linked_and_oversized_targets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let src = root.join("src");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
        fs::write(src.join("nested/Cargo.toml"), "[package]\nname='nested'").unwrap();
        let card = "fn Card() -> View { return (<div/>); }";
        fs::write(src.join("nested/Card.rui"), card).unwrap();
        fs::write(src.join("Card.rui"), card).unwrap();
        fs::write(
            src.join("Big.rui"),
            format!(
                "fn Big() -> View {{ return (<div/>); }}{}",
                " ".repeat(1024 * 1024)
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::write(
                root.join("Link.rui"),
                "fn Link() -> View { return (<div/>); }",
            )
            .unwrap();
            symlink(root.join("Link.rui"), src.join("Link.rui")).unwrap();
            symlink(&src, src.join("alias")).unwrap();
        }
        let root = root_uri(&root);
        let uri = format!("{root}/src/App.rui");
        let run = |authorized: &str, uri: &str, import: &str| {
            let replies = lsp(vec![
                json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"rootUri":authorized}}),
                open(
                    uri,
                    &format!("use {import}; fn App() -> View {{ return (\n<Panel/>); }}"),
                ),
                request(uri, "definition", 2),
                request(uri, "hover", 2),
                json!({"jsonrpc":"2.0","id":2,"method":"completionItem/resolve","params":{"label":"Panel","data":{"uri":uri}}}),
            ]);
            let denied = replies[2]["result"].is_null();
            assert_eq!(replies[3]["result"].is_null(), denied);
            assert_eq!(replies[4]["result"]["detail"].is_null(), denied);
            replies[2]["result"].clone()
        };
        let local = "crate::Card as Panel";
        assert!(!run(&root, &uri, local).is_null());
        for import in [
            "crate::Big as Panel",
            "crate::nested::Card as Panel",
            #[cfg(unix)]
            "crate::Link as Panel",
            #[cfg(unix)]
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
        for bad in [
            #[cfg(unix)]
            "alias/App",
            "%2e%2e/src/App",
            "%2FApp",
            "%5CApp",
        ] {
            assert!(run(&root, &format!("{root}/src/{bad}.rui"), local).is_null());
        }
    }
}

#[test]
fn lsp_complete_component_checks_are_vocabulary_independent() {
    let uri = "untitled:App.rui";
    let custom = "fn App()->View {return (<acme class=\"private-alias\"/>);}";
    let projected = "struct State; #[rui::project] fn display(_: &State)->u8 {0}\nfn App()->View {return (<acme>{state.name}</acme>);}";
    let replies = lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"rui","version":1,"text":custom}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":projected}]}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ]);
    assert_eq!(replies[1]["params"]["diagnostics"], json!([]));
    let diag = &replies[2]["params"]["diagnostics"][0];
    assert!(diag["message"].as_str().unwrap().contains("exposes `view`"));
    assert_eq!(
        diag["range"]["start"],
        json!({"line":1,"character":projected.lines().nth(1).unwrap().find("state").unwrap()})
    );
}

#[test]
fn lsp_nested_src_does_not_hide_a_reserved_directory() {
    let uri = if cfg!(windows) {
        "file:///C:/demo/src/gen/src/App.rui"
    } else {
        "file:///demo/src/gen/src/App.rui"
    };
    let replies = lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"rui","version":1,"text":"fn App()->View {return (<div/>);}"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ]);
    let diag = &replies[1]["params"]["diagnostics"][0];
    assert!(
        diag["message"]
            .as_str()
            .unwrap()
            .contains("gen: invalid Rust module name")
    );
}
