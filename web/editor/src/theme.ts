import * as monaco from 'monaco-editor/editor/editor.api.js';

type Colors = Record<string, string>;

// Monaco token names and the app's color token for each.
const tokens: [string, string][] = [
  ['', 'fg'], ['comment', 'comment'], ['string', 'string'], ['string.escape', 'operator'], ['regexp', 'string'],
  ['number', 'number'], ['constant', 'number'], ['keyword', 'keyword'], ['type', 'type'], ['namespace', 'type'],
  ['function', 'function'], ['operator', 'operator'], ['delimiter', 'punctuation'], ['annotation', 'attribute'],
  ['attribute.name', 'attribute'], ['attribute.value', 'string'], ['tag', 'tag'], ['metatag', 'tag'],
  ['key', 'attribute'], ['variable', 'fg'], ['variable.predefined', 'function'], ['predefined', 'function'],
];

export function applyTheme(dark: boolean, colors: Colors): void {
  const color = (name: string): string => colors[name] ?? (dark ? '#cccccc' : '#333333');
  const solid = (name: string): string => color(name).slice(1, 7);
  monaco.editor.defineTheme('app', {
    base: dark ? 'vs-dark' : 'vs',
    inherit: true,
    rules: tokens.map(([token, name]) => ({ token, foreground: solid(name) })),
    colors: {
      'editor.background': color('background'),
      'editorGutter.background': color('background'),
      'editor.foreground': color('fg'),
      'editorLineNumber.foreground': color('faint'),
      'editorLineNumber.activeForeground': color('muted'),
      'editor.selectionBackground': color('selection'),
      'editorCursor.foreground': color('accent'),
      'editor.lineHighlightBackground': color('hover'),
      'editor.lineHighlightBorder': '#00000000',
      'editorRuler.foreground': color('line'),
      'editorWidget.background': color('raised'),
      'editorWidget.border': color('line'),
      'diffEditor.insertedLineBackground': color('addBackground'),
      'diffEditor.removedLineBackground': color('deleteBackground'),
      'diffEditor.insertedTextBackground': color('addBackground'),
      'diffEditor.removedTextBackground': color('deleteBackground'),
      'diffEditor.unchangedRegionBackground': color('hunkBackground'),
      'diffEditor.unchangedRegionForeground': color('muted'),
      // Drawn over the change ruler, so it must let the marks through.
      'scrollbarSlider.background': `#${solid('muted')}26`,
      'scrollbarSlider.hoverBackground': `#${solid('muted')}40`,
      'scrollbarSlider.activeBackground': `#${solid('muted')}59`,
      'menu.background': color('raised'),
      'menu.foreground': color('fg'),
      focusBorder: color('accent'),
    },
  });
  monaco.editor.setTheme('app');
  for (const [name, value] of Object.entries(colors)) {
    document.documentElement.style.setProperty(`--${name}`, value);
  }
  document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
}
