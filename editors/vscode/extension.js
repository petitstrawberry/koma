// Completion for koma decks: asks the `koma` command what can be typed at
// the cursor (`koma complete`), so what is offered is what koma accepts.
// Plain JavaScript with no dependencies: the folder is the extension.

const vscode = require('vscode');
const { spawn } = require('child_process');

/** Whether the document is a koma deck: front matter that says `koma:`. */
function isDeck(doc) {
  if (doc.lineCount === 0 || doc.lineAt(0).text.trim() !== '---') return false;
  for (let i = 1; i < Math.min(doc.lineCount, 200); i++) {
    const line = doc.lineAt(i).text;
    if (line.trim() === '---') return false;
    if (/^\s*koma\s*:/.test(line)) return true;
  }
  return false;
}

/** Runs `bin` with `input` on its standard input; its output, or null. */
function run(bin, args, input, cwd, token) {
  return new Promise((resolve) => {
    let out = '';
    let done = false;
    const finish = (v) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      resolve(v);
    };
    let child;
    try {
      child = spawn(bin, args, { cwd, stdio: ['pipe', 'pipe', 'ignore'] });
    } catch {
      return resolve(null);
    }
    const timer = setTimeout(() => {
      child.kill();
      finish(null);
    }, 3000);
    token.onCancellationRequested(() => {
      child.kill();
      finish(null);
    });
    // No `koma`, or one too old to know `complete`: nothing is offered.
    child.on('error', () => finish(null));
    child.stdin.on('error', () => {});
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (d) => (out += d));
    child.on('close', (code) => finish(code === 0 ? out : null));
    child.stdin.end(input);
  });
}

const KINDS = {
  key: vscode.CompletionItemKind.Property,
  value: vscode.CompletionItemKind.EnumMember,
  layout: vscode.CompletionItemKind.Class,
  component: vscode.CompletionItemKind.Function,
  plugin: vscode.CompletionItemKind.Module,
  flag: vscode.CompletionItemKind.Keyword,
  attribute: vscode.CompletionItemKind.Field,
  file: vscode.CompletionItemKind.File,
};

async function provideCompletionItems(doc, position, token) {
  if (!isDeck(doc)) return undefined;
  const bin = vscode.workspace.getConfiguration('koma', doc.uri).get('path') || 'koma';
  const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
  const out = await run(bin, ['complete', doc.fileName, '--at', `${position.line}:${position.character}`], doc.getText(), folder ? folder.uri.fsPath : undefined, token);
  if (!out) return undefined;
  let answer;
  try {
    answer = JSON.parse(out);
  } catch {
    return undefined;
  }
  if (!answer || !Array.isArray(answer.items)) return undefined;
  const range = new vscode.Range(position.translate(0, -Math.min(answer.replace || 0, position.character)), position);
  return answer.items.map((it, i) => {
    const item = new vscode.CompletionItem(it.label, KINDS[it.kind] ?? vscode.CompletionItemKind.Text);
    item.insertText = it.insert;
    item.range = range;
    item.detail = it.detail || undefined;
    // koma's order: its own before plugins, flags before keys.
    item.sortText = String(i).padStart(4, '0');
    // After `kind=`, `figs/` or `theme: ` the values come next.
    if (/[=/]$|: $/.test(it.insert)) {
      item.command = { command: 'editor.action.triggerSuggest', title: '' };
    }
    return item;
  });
}

function activate(context) {
  context.subscriptions.push(
    vscode.languages.registerCompletionItemProvider({ language: 'markdown' }, { provideCompletionItems }, ' ', ':', '{', '.', '=', '(', '/')
  );
}

module.exports = { activate, deactivate() {}, isDeck, provideCompletionItems };
