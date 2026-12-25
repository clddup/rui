// Exercise the relocated SDK's own JSON-RPC dependency and language server.
// This is a protocol smoke test, not a substitute for running the VS Code host.
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { readFileSync } = require('node:fs');
const { createRequire } = require('node:module');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const [sdk, client] = process.argv.slice(2);
const extension = createRequire(path.join(sdk, 'vscode/extension.js'));
const modules = path.join(sdk, 'vscode/node_modules') + path.sep;
for (const id of ['vscode-languageclient/node', 'vscode-jsonrpc/node']) {
    assert(extension.resolve(id).startsWith(modules), `external dependency: ${id}`);
}
const rpc = extension('vscode-jsonrpc/node');
const server = spawn(path.join(sdk, 'bin/cargo-rui'), ['lsp'], { stdio: ['pipe', 'pipe', 'inherit'] });
const connection = rpc.createMessageConnection(new rpc.StreamMessageReader(server.stdout), new rpc.StreamMessageWriter(server.stdin));
const timeout = setTimeout(() => server.kill(), 15000);
server.on('exit', code => {
    clearTimeout(timeout);
    connection.dispose();
    if (code !== 0) process.exitCode = 1;
});
connection.listen();

async function check() {
    const root = path.join(sdk, 'rui');
    const uri = (...parts) => pathToFileURL(path.join(root, ...parts)).href;
    const workspaceFolders = [root, client].map(dir => ({ uri: pathToFileURL(dir).href, name: path.basename(dir) }));
    const init = await connection.sendRequest('initialize', { workspaceFolders, capabilities: {} });
    assert(init.capabilities.definitionProvider);
    assert(init.capabilities.hoverProvider);
    assert(init.capabilities.completionProvider.resolveProvider);
    await connection.sendNotification('initialized', {});
    const base = 'examples/workbench/src';
    const doc = uri(base, 'Workbench.rui');
    const text = readFileSync(path.join(root, base, 'Workbench.rui'), 'utf8');
    await connection.sendNotification('textDocument/didOpen', { textDocument: { uri: doc, text, languageId: 'rui', version: 1 } });
    const lines = text.split('\n');
    const line = lines.findIndex(s => s.includes('<DataDesk '));
    const request = (method, key) => {
        const character = lines[line].indexOf(key);
        assert(character >= 0);
        return connection.sendRequest('textDocument/' + method, { textDocument: { uri: doc }, position: { line, character: character + 2 } });
    };
    const tag = await request('definition', 'DataDesk');
    const event = await request('definition', 'onStatus');
    assert.equal(tag.uri, uri(base, 'DataDesk.rui'));
    assert.equal(event.uri, tag.uri);
    const target = readFileSync(path.join(root, base, 'DataDesk.rui'), 'utf8').split('\n');
    const declaration = target[tag.range.start.line];
    assert.match(declaration, /fn DataDesk\(\) -> View/);
    assert.equal(declaration.slice(tag.range.start.character, tag.range.end.character), 'DataDesk');
    assert.match(target[event.range.start.line], /pub on_status:/);
    const symbols = await connection.sendRequest('textDocument/documentSymbol', { textDocument: { uri: doc } });
    assert(symbols.some(symbol => symbol.name === 'Workbench' && symbol.kind === 12));
    const hints = await request('completion', 'onStatus');
    assert((hints.items ?? hints).some(item => item.label === 'onStatus'));
    assert.deepEqual(await connection.sendRequest('textDocument/formatting', { textDocument: { uri: doc }, options: { tabSize: 4, insertSpaces: true } }), []);
    const hover = await request('hover', 'onStatus');
    assert.equal(hover.contents.value, 'onStatus → on_status: rui::Callback<String>');
    async function at(file, prefix, token) {
        const text = readFileSync(path.join(root, file), 'utf8');
        const document = { uri: uri(file) };
        await connection.sendNotification('textDocument/didOpen', { textDocument: { ...document, text, languageId: 'rui', version: 1 } });
        const lines = text.split('\n');
        const line = lines.findIndex(s => s.includes(prefix));
        assert(line >= 0 && lines[line].includes(token));
        const position = { line, character: lines[line].indexOf(token) + 2 };
        return method => connection.sendRequest('textDocument/' + method, { textDocument: document, position });
    }
    const external = await at('tests/consumer/src/Extensions.rui', '<StepButton ', 'onStep');
    assert.equal((await external('definition')).uri, uri('tests/widget-lib/src/StepButton.rui'));
    assert.equal((await external('hover')).contents.value, 'onStep → on_step: rui::Callback<crate::Step>');
    const asset = await at('tests/core/src/Media.rui', 'rui::asset!("square.svg")', 'square.svg');
    const assets = await asset('completion');
    assert((assets.items ?? assets).some(item => item.textEdit.newText === 'square.svg'));
    const app = path.join(client, 'src/App.rui');
    const document = { uri: pathToFileURL(app).href };
    const saved = readFileSync(app, 'utf8');
    await connection.sendNotification('textDocument/didOpen', { textDocument: { ...document, text: saved, languageId: 'rui', version: 1 } });
    // Keep the emoji inside a text literal; the new prefix includes a UTF-16 surrogate pair.
    const edited = saved.replace('中文', '"中文🎨色"');
    assert.notEqual(edited, saved);
    await connection.sendNotification('textDocument/didChange', { textDocument: { ...document, version: 2 }, contentChanges: [{ text: edited }] });
    const row = edited.split('\n')[3];
    assert(row.includes('<Card value='));
    const cursor = { textDocument: document, position: { line: 3, character: row.indexOf('value') + 2 } };
    const props = await connection.sendRequest('textDocument/completion', cursor);
    const edit = (props.items ?? props).find(item => item.label === 'value').textEdit;
    assert.equal(edit.range.start.line, cursor.position.line);
    assert.equal(edit.range.end.line, cursor.position.line);
    assert.equal(row.slice(0, edit.range.start.character) + edit.newText + row.slice(edit.range.end.character), row);
    const field = await connection.sendRequest('textDocument/definition', cursor);
    const card = path.join(client, 'src/Card.rui');
    assert.equal(field.uri, pathToFileURL(card).href);
    const { start, end } = field.range;
    assert.equal(start.line, end.line);
    assert.equal(readFileSync(card, 'utf8').split('\n')[start.line].slice(start.character, end.character), 'value');
    // The relocated editor must resolve icons from its own pinned CLI, with
    // no checkout, icon files or network required by the application.
    const literal = '<Glyph label="🔎" name="rui:search"/>';
    const iconDoc = 'use rui_kit::Icon as Glyph; fn App() -> View { return (\n' + literal + '); }';
    await connection.sendNotification('textDocument/didChange', { textDocument: { ...document, version: 3 }, contentChanges: [{ text: iconDoc }] });
    const point = { textDocument: document, position: { line: 1, character: literal.indexOf('search') + 3 } };
    const names = await connection.sendRequest('textDocument/completion', point);
    const search = (names.items ?? names).find(item => item.label === 'rui:search');
    assert(search && !search.documentation);
    const resolved = await connection.sendRequest('completionItem/resolve', search);
    const preview = await connection.sendRequest('textDocument/hover', point);
    assert.deepEqual(preview.contents, resolved.documentation);
    assert.match(preview.contents.value, /data:image\/png;base64,iVBOR/);
    const filterDoc = 'use rui_kit::SearchField; fn App() -> View { return (\n<SearchField />); }';
    await connection.sendNotification('textDocument/didChange', { textDocument: { ...document, version: 4 }, contentChanges: [{ text: filterDoc }] });
    const fields = await connection.sendRequest('textDocument/completion', {
        textDocument: document, position: { line: 1, character: '<SearchField '.length },
    });
    for (const key of ['clear_label', 'onInput', 'onSubmit']) {
        assert((fields.items ?? fields).some(item => item.label === key), key);
    }
    await connection.sendRequest('shutdown', null);
    await connection.sendNotification('exit');
    console.log('[PASS] SDK JSON-RPC: definition, event, symbols, completion, hover, path dependency, SVG, icon preview, SearchField, formatting');
}
check().catch(error => {
    console.error(error);
    process.exitCode = 1;
    server.kill();
});
