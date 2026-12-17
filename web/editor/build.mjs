// Bundles the page into crates/infrastructure/assets/editor, which is
// committed so building the app needs no Node.
import * as esbuild from 'esbuild';
import { copyFile, mkdir, rm } from 'node:fs/promises';

const out = '../../crates/infrastructure/assets/editor';
const monaco = 'node_modules/monaco-editor';
const options = {
  bundle: true,
  minify: true,
  format: 'iife',
  target: ['safari15', 'chrome109'],
  legalComments: 'none',
  charset: 'utf8',
};

// The worker is started from a blob (custom protocols cannot serve
// workers on every platform), so its source is text inside the page.
const worker = await esbuild.build({
  ...options,
  write: false,
  entryPoints: [`${monaco}/esm/vs/editor/editor.worker.js`],
});
const inlineWorker = {
  name: 'inline-worker',
  setup(build) {
    build.onResolve({ filter: /^editor-worker-source$/ }, () => ({ path: 'worker', namespace: 'worker' }));
    build.onLoad({ filter: /.*/, namespace: 'worker' }, () => ({
      contents: worker.outputFiles[0].text,
      loader: 'text',
    }));
  },
};

await rm(out, { recursive: true, force: true });
await mkdir(out, { recursive: true });
await esbuild.build({
  ...options,
  entryPoints: { editor: 'src/main.ts' },
  outdir: out,
  loader: { '.ttf': 'file' },
  assetNames: '[name]',
  plugins: [inlineWorker],
});
await copyFile('src/index.html', `${out}/index.html`);
await copyFile(`${monaco}/LICENSE`, `${out}/LICENSE-monaco.txt`);
await copyFile(`${monaco}/ThirdPartyNotices.txt`, `${out}/NOTICES-monaco.txt`);
