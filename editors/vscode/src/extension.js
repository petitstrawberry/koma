// The mekuru extension's code: starts `mekuru lsp` and connects VS Code to it.
// Everything mekuru knows (diagnostics, completion, hints, the outline) comes
// from that server, so it is what the installed mekuru accepts.

const vscode = require('vscode');
const { LanguageClient, State } = require('vscode-languageclient/node');

let client;
let told = false;

function command() {
  return vscode.workspace.getConfiguration('mekuru').get('path') || 'mekuru';
}

async function start() {
  const bin = command();
  const run = { command: bin, args: ['lsp'] };
  client = new LanguageClient('mekuru', 'mekuru', { run, debug: run }, {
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
      .showWarningMessage(`mekuru: could not start \`${bin} lsp\`. Install mekuru (a version with \`mekuru lsp\`), or set "mekuru.path" to the mekuru command. Highlighting and snippets still work.`, open)
      .then((picked) => {
        if (picked === open) vscode.commands.executeCommand('workbench.action.openSettings', 'mekuru.path');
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
      if (!e.affectsConfiguration('mekuru.path')) return;
      told = false;
      await stop();
      await start();
    }),
    vscode.commands.registerCommand('mekuru.restart', async () => {
      told = false;
      await stop();
      await start();
    })
  );
  await start();
}

module.exports = { activate, deactivate: stop };
