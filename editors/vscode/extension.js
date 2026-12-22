const vscode = require('vscode');

let client;

function activate(context) {
  if (vscode.workspace.isTrusted) return start();
  context.subscriptions.push(vscode.workspace.onDidGrantWorkspaceTrust(start));
}

async function start() {
  const { LanguageClient } = require('vscode-languageclient/node');
  const command = vscode.workspace.getConfiguration('rui').get('serverPath', 'cargo-rui');
  client = new LanguageClient(
    'rui', 'Rui',
    // The default is stdio. Explicit TransportKind.stdio would append --stdio.
    { command, args: ['lsp'] },
    { documentSelector: [{ scheme: 'file', language: 'rui' }] }
  );
  try {
    await client.start();
  } catch (error) {
    // LanguageClient already reports connection failures in VS Code.
    console.error('Could not start cargo-rui lsp. Check rui.serverPath.', error);
  }
}

function deactivate() {
  if (client?.isRunning()) return client.dispose();
}

module.exports = { activate, deactivate };
