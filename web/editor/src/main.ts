import { Early } from './early.ts';
import * as monaco from 'monaco-editor/editor/editor.api.js';
import 'monaco-editor/features/register.all.js';
import 'monaco-editor/basic-languages/monaco.contribution.js';
import workerSource from 'editor-worker-source';
import './style.css';
import { grammars } from './grammars.ts';
import { languageFor } from './languages.ts';
import { showMedia } from './media.ts';
import type { BlameLine, Choice, Command, ConflictContent, Content, DiffContent, Doc, Event, MediaContent } from './protocol.ts';
import { appShortcut, clipboardCommand } from './shortcuts.ts';
import { applyTheme } from './theme.ts';

type CodeEditor = monaco.editor.IStandaloneCodeEditor;

declare global {
  interface Window { ipc: { postMessage(message: string): void }; receive(command: Command): void }
}

const mac = navigator.userAgent.includes('Macintosh');
const root = document.getElementById('root')!;
const post = (event: Event): void => window.ipc.postMessage(JSON.stringify(event));

window.addEventListener('error', (event) => post({ type: 'failed', message: event.message }));

let font = { fontFamily: 'monospace', fontSize: 12 };
let labels: Record<string, string> = {};
const label = (name: string, ...values: string[]): string =>
  values.reduce((text, value) => text.replace('{}', value), labels[name] ?? name);

self.MonacoEnvironment = {
  getWorker() {
    const url = URL.createObjectURL(new Blob([workerSource], { type: 'text/javascript' }));
    return new Worker(url);
  },
};
for (const [id, { grammar, config }] of Object.entries(grammars)) {
  monaco.languages.register({ id });
  monaco.languages.setMonarchTokensProvider(id, grammar);
  if (config) monaco.languages.setLanguageConfiguration(id, config);
}

const options = (): monaco.editor.IEditorOptions & monaco.editor.IGlobalEditorOptions => ({
  ...font,
  automaticLayout: true,
  minimap: { enabled: false },
  scrollBeyondLastLine: false,
  // File text is untrusted: no links to open, and odd characters shown.
  links: false,
  unicodeHighlight: { ambiguousCharacters: false, invisibleCharacters: true, nonBasicASCII: false },
  quickSuggestions: false,
  suggestOnTriggerCharacters: false,
  wordBasedSuggestions: 'off',
  unusualLineTerminators: 'off',
  fixedOverflowWidgets: true,
});

// Models by document key, so a tab keeps its undo history and position.
interface Entry { model: monaco.editor.ITextModel; view: monaco.editor.ICodeEditorViewState | null; applying: boolean; revision: number }
const documents = new Map<string, Entry>();

function modelFor(path: string, text: string): monaco.editor.ITextModel {
  const language = languageFor(path);
  const uri = monaco.Uri.from({ scheme: 'code', path: `/${crypto.randomUUID()}/${path}` });
  const model = monaco.editor.createModel(text, language ?? undefined, uri);
  // Offsets are exchanged with the app, whose texts use \n only.
  model.setEOL(monaco.editor.EndOfLineSequence.LF);
  return model;
}

function entryFor(doc: Doc): Entry {
  let entry = documents.get(doc.key);
  if (!entry) {
    entry = { model: modelFor(doc.path, doc.text), view: null, applying: false, revision: doc.revision };
    const created = entry;
    created.model.onDidChangeContent((change) => {
      if (created.applying) return;
      post({
        type: 'edited',
        key: doc.key,
        revision: created.revision,
        edits: change.changes.map((c) => ({ offset: c.rangeOffset, length: c.rangeLength, text: c.text })),
        length: created.model.getValueLength(),
      });
    });
    documents.set(doc.key, created);
  } else if (entry.revision !== doc.revision) {
    // Reloaded or discarded: one undoable change. The same revision keeps
    // what is here, which may be newer than what the app knows.
    entry.revision = doc.revision;
    entry.applying = true;
    entry.model.pushEditOperations([], [{ range: entry.model.getFullModelRange(), text: doc.text }], () => null);
    entry.applying = false;
  }
  return entry;
}

// What is on screen, and how to take it down.
// A preview has no editor; only a preview has something to pause.
interface View {
  kind: Content['kind']; key: string; editor?: CodeEditor;
  update(content: Content): boolean; pause?(): void; dispose(): void;
}
let view: View | null = null;

function element(tag: string, className = '', text = ''): HTMLElement {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  return node;
}

function button(text: string, run: () => void, extra: { danger?: boolean; pressed?: boolean; disabled?: boolean } = {}): HTMLElement {
  const node = element('button', extra.danger ? 'danger' : '', text) as HTMLButtonElement;
  node.type = 'button';
  node.disabled = extra.disabled ?? false;
  if (extra.pressed !== undefined) node.setAttribute('aria-pressed', String(extra.pressed));
  node.addEventListener('click', run);
  return node;
}

function watchSelection(editor: CodeEditor): void {
  editor.onDidChangeCursorSelection((event) => post({ type: 'selection', any: !event.selection.isEmpty() }));
}

function documentView(doc: Doc, host: HTMLElement): { editor: CodeEditor; show(doc: Doc): void; dispose(): void } {
  const editor = monaco.editor.create(host, { ...options(), model: null });
  watchSelection(editor);
  let shown: Entry | null = null;
  const show = (next: Doc): void => {
    const entry = entryFor(next);
    editor.updateOptions({ readOnly: next.readOnly, renderLineHighlight: next.readOnly ? 'none' : 'line' });
    if (entry === shown) return;
    if (shown) shown.view = editor.saveViewState();
    shown = entry;
    editor.setModel(entry.model);
    editor.restoreViewState(entry.view);
    post({ type: 'selection', any: !(editor.getSelection()?.isEmpty() ?? true) });
  };
  show(doc);
  return {
    editor,
    show,
    dispose: () => {
      if (shown) shown.view = editor.saveViewState();
      editor.dispose();
    },
  };
}

function showDocument(doc: Doc): View {
  const host = element('div', 'fill');
  root.append(host);
  const inner = documentView(doc, host);
  return {
    kind: 'document', key: doc.key, editor: inner.editor, dispose: inner.dispose,
    update: (content) => {
      if (content.kind !== 'document') return false;
      inner.show(content.doc);
      return true;
    },
  };
}

function showDiff(content: DiffContent): View {
  const host = element('div', 'fill');
  root.append(host);
  const layout = (c: DiffContent): monaco.editor.IDiffEditorOptions => ({
    renderSideBySide: c.sideBySide,
    hideUnchangedRegions: { enabled: !c.fullFile, contextLineCount: 3, minimumLineCount: 3 },
    rulers: c.guideColumn ? [c.guideColumn] : [],
  });
  const diff = monaco.editor.createDiffEditor(host, {
    ...options(), ...layout(content), readOnly: true, originalEditable: false, renderLineHighlight: 'none',
    useInlineViewWhenSpaceIsLimited: false, renderMarginRevertIcon: false, renderGutterMenu: false,
    ignoreTrimWhitespace: false, maxComputationTime: 2000,
  });
  const editor = diff.getModifiedEditor() as CodeEditor;
  watchSelection(editor);
  const trailing = editor.createDecorationsCollection();
  let models: monaco.editor.IDiffEditorModel | null = null;
  let zones: string[] = [];
  let widgets: monaco.editor.IOverlayWidget[] = [];

  // Each hunk's buttons sit in a row of their own above its first change.
  // The row is a view zone (which makes room); the buttons are an overlay,
  // since zones lie below the text and get no clicks.
  const placeHunks = (c: DiffContent): void => {
    for (const widget of widgets) editor.removeOverlayWidget(widget);
    widgets = [];
    editor.changeViewZones((accessor) => {
      zones.forEach((zone) => accessor.removeZone(zone));
      zones = [];
      if (c.actions.length === 0) return;
      for (const hunk of c.hunks) {
        const bar = element('div', 'hunk');
        bar.style.position = 'absolute';
        for (const action of c.actions) {
          bar.append(button(label(action), () => post({ type: 'hunk', revision: c.revision, index: hunk.index, action }), { danger: action === 'discard' }));
        }
        const widget: monaco.editor.IOverlayWidget = {
          getId: () => `hunk-${hunk.index}`, getDomNode: () => bar, getPosition: () => null,
        };
        editor.addOverlayWidget(widget);
        widgets.push(widget);
        zones.push(accessor.addZone({
          afterLineNumber: Math.max(0, hunk.line - 1),
          heightInPx: 24,
          domNode: element('div'),
          onDomNodeTop: (top) => { bar.style.top = `${top}px`; },
          onComputedHeight: (height) => { bar.style.height = `${height}px`; },
        }));
      }
    });
  };
  const show = (c: DiffContent): void => {
    diff.updateOptions(layout(c));
    const same = models?.original.getValue() === c.original && models.modified.getValue() === c.modified;
    if (!same) {
      const old = models;
      models = { original: modelFor(c.path, c.original), modified: modelFor(c.path, c.modified) };
      diff.setModel(models);
      old?.original.dispose();
      old?.modified.dispose();
    }
    placeHunks(c);
    const model = models!.modified;
    trailing.set(c.trailingWhitespace.filter((line) => line <= model.getLineCount()).map((line) => {
      const end = model.getLineMaxColumn(line);
      const start = model.getLineLastNonWhitespaceColumn(line) || 1;
      return { range: new monaco.Range(line, start, line, end), options: { inlineClassName: 'trailing' } };
    }));
  };
  show(content);
  return {
    kind: 'diff', key: content.key, editor,
    update: (next) => {
      if (next.kind !== 'diff' || next.key !== content.key) return false;
      show(next);
      return true;
    },
    dispose: () => {
      diff.dispose();
      models?.original.dispose();
      models?.modified.dispose();
    },
  };
}

function showBlame(doc: Doc, lines: BlameLine[]): View {
  const gutter = element('div', 'gutter');
  const host = element('div', 'fill');
  root.append(gutter, host);
  const inner = documentView(doc, host);
  const { editor } = inner;
  // Only the rows in view exist.
  const draw = (): void => {
    const height = editor.getOption(monaco.editor.EditorOption.lineHeight);
    const top = editor.getScrollTop();
    const first = Math.max(0, Math.floor(top / height) - 2);
    const last = Math.min(lines.length, first + Math.ceil(editor.getLayoutInfo().height / height) + 4);
    const rows: HTMLElement[] = [];
    for (let index = first; index < last; index++) {
      const line = lines[index]!;
      const node = element('div', '', line.label);
      node.classList.toggle('first', line.label !== '');
      node.classList.toggle('uncommitted', line.uncommitted);
      node.style.cssText = `top:${editor.getTopForLineNumber(index + 1) - top}px;height:${height}px;line-height:${height}px`;
      node.style.setProperty('--shade', String(line.uncommitted ? 0.12 : 0.04 + line.age * 0.06));
      const { row } = line;
      if (row !== null) {
        node.classList.add('link');
        node.addEventListener('click', () => post({ type: 'blameRow', row }));
      }
      rows.push(node);
    }
    gutter.replaceChildren(...rows);
  };
  // The gutter has no room for folded or wrapped lines.
  editor.updateOptions({ folding: false, wordWrap: 'off', stickyScroll: { enabled: false } });
  editor.onDidScrollChange(draw);
  editor.onDidLayoutChange(draw);
  gutter.addEventListener('wheel', (event) => editor.setScrollTop(editor.getScrollTop() + event.deltaY), { passive: true });
  draw();
  return { kind: 'blame', key: doc.key, editor, dispose: inner.dispose, update: () => false };
}

function showConflicts(content: ConflictContent): View {
  const host = element('div', 'fill conflicts');
  const cards = element('div', 'cards');
  const bar = element('div', 'bar');
  const result = element('div', 'result');
  host.append(cards, bar, result);
  root.append(host);
  const inner = documentView(content.doc, result);

  const side = (caption: string, code: string, chosen: boolean): HTMLElement => {
    const node = element('div', `side${chosen ? ' chosen' : ''}`);
    const pre = element('pre', '', code === '' ? '—' : code);
    pre.style.fontFamily = font.fontFamily;
    pre.style.fontSize = `${font.fontSize}px`;
    node.append(element('div', 'state', caption), pre);
    if (code !== '') {
      // Monaco escapes the text in the HTML it returns.
      void monaco.editor.colorize(code, inner.editor.getModel()?.getLanguageId() ?? 'plaintext', {})
        .then((html) => { pre.innerHTML = html; });
    }
    return node;
  };
  const choices: [Choice, string][] = [
    ['ours', 'keepCurrent'], ['theirs', 'keepIncoming'],
    ['ours-theirs', 'bothCurrentFirst'], ['theirs-ours', 'bothIncomingFirst'],
  ];
  const show = (c: ConflictContent): void => {
    host.dir = labels.direction === 'rtl' ? 'rtl' : 'ltr';
    const scroll = cards.scrollTop;
    cards.replaceChildren(...c.conflicts.map((conflict, index) => {
      const decided = conflict.choice !== 'unresolved';
      const card = element('section', `card${decided ? '' : ' open'}`);
      const header = element('header');
      const name = choices.find(([choice]) => choice === conflict.choice)?.[1];
      header.append(element('span', '', label('conflict', String(index + 1))),
        element('span', 'state', label(name ?? 'notResolved')));
      const sides = element('div', 'sides');
      sides.append(
        side(label('current', c.oursLabel), conflict.ours, decided && conflict.choice !== 'theirs'),
        side(label('incoming', c.theirsLabel), conflict.theirs, decided && conflict.choice !== 'ours'),
      );
      const buttons = element('div', 'choices');
      buttons.append(...choices.map(([choice, text]) =>
        button(label(text), () => post({ type: 'conflict', index, choice }),
          { pressed: conflict.choice === choice, disabled: c.locked })));
      card.append(header, sides, buttons);
      return card;
    }));
    cards.scrollTop = scroll;
    bar.replaceChildren(element('span', '', label(c.edited ? 'resultEdited' : 'result')));
    if (c.edited) bar.append(button(label('reset'), () => post({ type: 'resetConflicts' })));
    inner.show(c.doc);
  };
  show(content);
  return {
    kind: 'conflicts', key: content.doc.key, editor: inner.editor, dispose: inner.dispose,
    update: (next) => {
      if (next.kind !== 'conflicts') return false;
      show(next);
      return true;
    },
  };
}

function showPreview(content: MediaContent): View {
  const host = element('div', 'fill media');
  root.append(host);
  // No text is selected in a preview.
  post({ type: 'selection', any: false });
  return { kind: 'media', key: content.key, update: () => false, ...showMedia(host, content, label) };
}

function show(content: Content): void {
  if (view?.kind === content.kind && view.update(content)) return;
  view?.dispose();
  root.replaceChildren();
  switch (content.kind) {
    case 'document': view = showDocument(content.doc); break;
    case 'diff': view = showDiff(content); break;
    case 'blame': view = showBlame(content.doc, content.lines); break;
    case 'conflicts': view = showConflicts(content); break;
    case 'media': view = showPreview(content); break;
  }
}

// The editor with the keyboard focus (either side of a diff), or the main one.
const focused = (): CodeEditor | undefined =>
  (monaco.editor.getEditors().find((editor) => editor.hasTextFocus()) as CodeEditor | undefined) ?? view?.editor;

function edit(command: 'undo' | 'redo' | 'cut' | 'copy' | 'paste'): void {
  const editor = focused();
  const model = editor?.getModel();
  if (!editor || !model) return;
  const writable = !editor.getOption(monaco.editor.EditorOption.readOnly);
  if (command === 'undo' || command === 'redo') {
    editor.trigger('app', command, null);
  } else if (command === 'paste') {
    if (writable) post({ type: 'pasteRequest' });
  } else {
    const selections = (editor.getSelections() ?? []).filter((selection) => !selection.isEmpty());
    if (selections.length === 0) return;
    post({ type: 'copy', text: selections.map((s) => model.getValueInRange(s, monaco.editor.EndOfLinePreference.LF)).join('\n') });
    if (command === 'cut' && writable) {
      editor.pushUndoStop();
      editor.executeEdits('app', selections.map((range) => ({ range, text: '' })));
      editor.pushUndoStop();
    }
  }
}

const marks = new Map<string, string[]>();
const earlyMarks = new Early<Extract<Command, { type: 'marks' }>>();
function mark(command: Extract<Command, { type: 'marks' }>): void {
  const entry = documents.get(command.key);
  if (!entry) {
    earlyMarks.keep(command.key, command);
    return;
  }
  const count = entry.model.getLineCount();
  const lines = (numbers: number[], name: string): monaco.editor.IModelDeltaDecoration[] =>
    numbers.map((line) => ({
      range: new monaco.Range(Math.min(line, count), 1, Math.min(line, count), 1),
      options: { isWholeLine: true, linesDecorationsClassName: name },
    }));
  marks.set(command.key, entry.model.deltaDecorations(marks.get(command.key) ?? [], [
    ...lines(command.added, 'mark-added'),
    ...lines(command.modified, 'mark-modified'),
    ...lines(command.deleted, 'mark-deleted'),
  ]));
}

window.receive = (command) => {
  switch (command.type) {
    case 'show': {
      show(command.content);
      const early = command.content.kind === 'document' ? earlyMarks.take(command.content.doc.key) : undefined;
      if (early) mark(early);
      break;
    }
    case 'forget':
      earlyMarks.take(command.key);
      if (view?.key === command.key) {
        view.dispose();
        view = null;
        root.replaceChildren();
      }
      documents.get(command.key)?.model.dispose();
      documents.delete(command.key);
      marks.delete(command.key);
      break;
    case 'marks': mark(command); break;
    case 'theme':
      font = { fontFamily: command.fontFamily, fontSize: command.fontSize };
      applyTheme(command.dark, command.colors);
      monaco.editor.getEditors().forEach((editor) => editor.updateOptions(font));
      break;
    case 'labels':
      labels = command.labels;
      break;
    case 'edit': edit(command.command); break;
    case 'paste': focused()?.trigger('app', 'paste', { text: command.text, pasteOnNewLine: false }); break;
    case 'focus': view?.editor?.focus(); break;
    case 'pause': view?.pause?.(); break;
    case 'sendText': {
      const entry = documents.get(command.key);
      if (entry) {
        const text = entry.model.getValue(monaco.editor.EndOfLinePreference.LF);
        post({ type: 'text', key: command.key, revision: entry.revision, text });
      }
      break;
    }
  }
};

document.addEventListener('keydown', (event) => {
  const key = { key: event.key, ctrl: event.ctrlKey, meta: event.metaKey, shift: event.shiftKey, alt: event.altKey };
  const name = appShortcut(key, mac);
  const inField = event.target instanceof HTMLInputElement
    || (event.target instanceof HTMLTextAreaElement && !event.target.classList.contains('inputarea'));
  const clipboard = inField ? null : clipboardCommand(key, mac);
  if (name) post({ type: 'shortcut', name });
  else if (clipboard) edit(clipboard);
  else return;
  event.preventDefault();
  event.stopPropagation();
}, true);

// Escape closes Monaco's find box or menu first; only an Escape nothing
// in the page used reaches the app.
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !event.defaultPrevented) post({ type: 'shortcut', name: 'escape' });
});

post({ type: 'ready' });
