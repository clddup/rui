//! Synchronous full-text LSP. Only explicit component references may read
//! outside the open buffers, within the initial workspace and package.
mod completion;
mod document;
mod workspace;

use document::Document;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
    process::ExitCode,
};

pub fn run() -> io::Result<ExitCode> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut server = Server::default();
    while let Some(bytes) = frame(&mut input)? {
        let response = match serde_json::from_slice::<Value>(&bytes) {
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            Ok(msg) if msg["method"] == "exit" && msg.get("id").is_none() => {
                return Ok(if server.shutdown {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }
            Ok(msg) => server.handle(&msg),
        };
        // proc_macro2 retains a thread-local source map. No spans or syntax
        // trees escape one message, so old buffer versions can be reclaimed.
        proc_macro2::extra::invalidate_current_thread_spans();
        if let Some(response) = response {
            let body = response.to_string();
            write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
            output.flush()?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn frame(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut length = None;
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("Content-Length")
        {
            length = value.trim().parse::<u64>().ok();
        }
    }
    let length = length
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length"))?;
    let mut bytes = Vec::new();
    if input.take(length).read_to_end(&mut bytes)? as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(bytes))
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code,"message":message}})
}

#[derive(Default)]
struct Server {
    initialized: bool,
    shutdown: bool,
    documents: HashMap<String, Document>,
    workspace: workspace::Workspace,
}

impl Server {
    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let Some(method) = msg["method"].as_str() else {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        };
        let params = &msg["params"];
        let Some(id) = msg.get("id") else {
            if self.initialized && !self.shutdown {
                return self.notify(method, params);
            }
            return None;
        };
        let result = match self.request(method, params) {
            Ok(result) => json!({"jsonrpc":"2.0", "id":id, "result":result}),
            Err((code, message)) => error(id, code, message),
        };
        Some(result)
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, (i32, &'static str)> {
        if self.shutdown || (method == "initialize" && self.initialized) {
            return Err((-32600, "Invalid request"));
        }
        if method == "initialize" {
            self.initialized = true;
            self.workspace = workspace::Workspace::initialize(params);
            return Ok(json!({"capabilities":{
                "positionEncoding":"utf-16",
                "textDocumentSync":{"openClose":true,"change":1},
                "completionProvider":{"resolveProvider":true,"triggerCharacters":["<","/"," ","\"",":","-","#"]},
                "hoverProvider":true,
                "definitionProvider":true,
                "documentSymbolProvider":true,
                "documentFormattingProvider":true
            }}));
        }
        if !self.initialized {
            return Err((-32002, "Server not initialized"));
        }
        if method == "shutdown" {
            self.shutdown = true;
            return Ok(Value::Null);
        }
        let invalid = (-32602, "Invalid params");
        if method == "completionItem/resolve" {
            let label = params["label"].as_str().ok_or(invalid)?;
            return Ok(completion::resolve_item(self, params, label));
        }
        if !matches!(
            method,
            "textDocument/completion"
                | "textDocument/hover"
                | "textDocument/definition"
                | "textDocument/documentSymbol"
                | "textDocument/formatting"
        ) {
            return Err((-32601, "Method not found"));
        }
        let uri = params["textDocument"]["uri"].as_str().ok_or(invalid)?;
        let Some(doc) = self.documents.get(uri) else {
            return Ok(Value::Null);
        };
        match method {
            "textDocument/completion" => {
                let cursor = doc.offset(&params["position"]).ok_or(invalid)?;
                Ok(completion::items(self, uri, doc, cursor).unwrap_or_else(|| json!([])))
            }
            "textDocument/hover" | "textDocument/definition" => {
                let cursor = doc.offset(&params["position"]).ok_or(invalid)?;
                Ok(
                    completion::lookup(self, uri, doc, cursor, method == "textDocument/hover")
                        .unwrap_or(Value::Null),
                )
            }
            "textDocument/documentSymbol" => Ok(doc.symbols(uri)),
            _ => Ok(doc.formatting(uri)),
        }
    }

    fn notify(&mut self, method: &str, params: &Value) -> Option<Value> {
        let item = &params["textDocument"];
        let uri = item["uri"].as_str()?;
        let mut publish = json!({"uri":uri, "diagnostics":[]});
        if method == "textDocument/didClose" {
            self.documents.remove(uri);
        } else {
            let text = match method {
                "textDocument/didOpen" => item["text"].as_str()?,
                "textDocument/didChange" if self.documents.contains_key(uri) => {
                    let change = params["contentChanges"].as_array()?.last()?;
                    if !change["range"].is_null() {
                        return None;
                    }
                    change["text"].as_str()?
                }
                _ => return None,
            };
            let doc = Document::new(text);
            publish["diagnostics"] = doc.diagnostics(uri, &self.workspace);
            if let Some(errors) = publish["diagnostics"].as_array_mut()
                && errors.is_empty()
            {
                errors.extend(completion::icon_diagnostics(self, uri, &doc));
            }
            if item["version"].is_number() {
                publish["version"] = item["version"].clone();
            }
            self.documents.insert(uri.to_owned(), doc);
        }
        Some(json!({"jsonrpc":"2.0", "method":"textDocument/publishDiagnostics", "params":publish}))
    }
}
