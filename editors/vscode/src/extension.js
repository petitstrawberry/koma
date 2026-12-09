// The koma extension's code: starts `koma lsp` and connects VS Code to it.
// Everything koma knows (diagnostics, completion, hints, the outline) comes
// from that server, so it is what the installed koma accepts.

const vscode = require('vscode');
const { LanguageClient, State } = require('vscode-languageclient/node');

let client;
let told = false;

function command() {
  return vscode.workspace.getConfiguration('koma').get('path') || 'koma';
}

async function start() {
  const bin = command();
  const run = { command: bin, args: ['lsp'] };
  client = new LanguageClient('koma', 'koma', { run, debug: run }, {
    documentSelector: [{ language: 'markdown', scheme: 'file' }],
    // Not the output panel for every failure; one message below says what
    // to do. A server that stops later is started again by the client.
    revealOutputChannelOn: 4,
    initializationFailedHandler: () => false,
  });
  try {
    await client.start();
  } catch (e) {
    client = undefined;
    if (told) return;
    told = true;
    const open = 'Open Settings';
    // Not awaited: the message stays up until it is dismissed.
    vscode.window
      .showWarningMessage(`koma: could not start \`${bin} lsp\`. Install koma (a version with \`koma lsp\`), or set "koma.path" to the koma command. Highlighting and snippets still work.`, open)
      .then((picked) => {
        if (picked === open) vscode.commands.executeCommand('workbench.action.openSettings', 'koma.path');
      });
  }
}

async function stop() {
  const c = client;
  client = undefined;
  if (c && c.state !== State.Stopped) {
    try {
      await c.stop();
    } catch {
      // Already gone.
    }
  }
}

async function activate(context) {
  context.subscriptions.push(
    vscode.workspace.onDidChangeConfiguration(async (e) => {
      if (!e.affectsConfiguration('koma.path')) return;
      told = false;
      await stop();
      await start();
    }),
    vscode.commands.registerCommand('koma.restart', async () => {
      told = false;
      await stop();
      await start();
    })
  );
  await start();
}

module.exports = { activate, deactivate: stop };
