export interface Key { key: string; ctrl: boolean; meta: boolean; shift: boolean; alt: boolean }

// The app-wide shortcut `key` is, if any. The main modifier is Command on
// macOS and Ctrl elsewhere, as in the app.
export function appShortcut(key: Key, mac: boolean): string | null {
  if (key.key === 'Tab' && key.ctrl && !key.alt && !key.meta) {
    return key.shift ? 'previousTab' : 'nextTab';
  }
  const main = mac ? key.meta && !key.ctrl : key.ctrl && !key.meta;
  if (!main || key.alt) return null;
  const letter = key.key.toLowerCase();
  if (key.shift) {
    if (letter === 't') return 'train';
    if (letter === ',' || letter === '<') return 'repositorySettings';
    return null;
  }
  switch (letter) {
    case 's': return 'save';
    case 'w': return 'closeTab';
    case 'i': return 'agent';
    case 'j': return 'terminal';
    default: return null;
  }
}

// Clipboard commands, which go through the app: a web view without an Edit
// menu does not get them on macOS.
export function clipboardCommand(key: Key, mac: boolean): 'cut' | 'copy' | 'paste' | null {
  const main = mac ? key.meta && !key.ctrl : key.ctrl && !key.meta;
  if (!main || key.alt || key.shift) return null;
  switch (key.key.toLowerCase()) {
    case 'x': return 'cut';
    case 'c': return 'copy';
    case 'v': return 'paste';
    default: return null;
  }
}
