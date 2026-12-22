// Exercise the relocated SDK's own JSON-RPC dependency and language server.
// This is a protocol smoke test, not a substitute for running the VS Code host.
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { readFileSync } = require('node:fs');
const { createRequire } = require('node:module');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const sdk = process.argv[2];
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
    const init = await connection.sendRequest('initialize', { rootUri: uri(), capabilities: {} });
    assert(init.capabilities.definitionProvider);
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
    assert.match(target[event.range.start.line], /pub on_status:/);
    const hints = await request('completion', 'onStatus');
    assert((hints.items ?? hints).some(item => item.label === 'onStatus'));
    assert.deepEqual(await connection.sendRequest('textDocument/formatting', { textDocument: { uri: doc }, options: { tabSize: 4, insertSpaces: true } }), []);
    await connection.sendRequest('shutdown', null);
    await connection.sendNotification('exit');
    console.log('[PASS] SDK JSON-RPC: definition, event, completion, formatting');
}
check().catch(error => {
    console.error(error);
    process.exitCode = 1;
    server.kill();
});
