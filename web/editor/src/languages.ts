// File names and extensions Monaco's own registry does not map to the
// grammar that fits best.
const names: Record<string, string> = {
  'cargo.lock': 'toml', 'poetry.lock': 'toml', containerfile: 'dockerfile',
  makefile: 'makefile', gnumakefile: 'makefile', '.bashrc': 'shell', '.zshrc': 'shell',
  '.gitconfig': 'ini', '.editorconfig': 'ini', '.gitmodules': 'ini',
  '.prettierrc': 'json', '.babelrc': 'json',
};
const extensions: Record<string, string> = {
  toml: 'toml', slint: 'slint', mk: 'makefile', json: 'json', jsonc: 'json', webmanifest: 'json',
  zsh: 'shell', fish: 'shell', mm: 'objective-c', vue: 'html', svelte: 'html',
  plist: 'xml', xaml: 'xml', hh: 'cpp', tsx: 'typescript', jsx: 'javascript', po: 'po', diff: 'diff', patch: 'diff',
};

// The language for `path` known here; `null` leaves it to Monaco.
export function languageFor(path: string): string | null {
  const name = (path.split('/').pop() ?? path).toLowerCase();
  if (Object.hasOwn(names, name)) return names[name]!;
  const dot = name.lastIndexOf('.');
  if (dot <= 0) return null;
  const extension = name.slice(dot + 1);
  return Object.hasOwn(extensions, extension) ? extensions[extension]! : null;
}
