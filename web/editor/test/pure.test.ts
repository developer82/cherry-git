import assert from 'node:assert/strict';
import { test } from 'node:test';
import { languageFor } from '../src/languages.ts';
import { appShortcut, clipboardCommand, type Key } from '../src/shortcuts.ts';

const key = (name: string, parts: Partial<Key> = {}): Key =>
  ({ key: name, ctrl: false, meta: false, shift: false, alt: false, ...parts });

test('the main modifier is Command on macOS and Ctrl elsewhere', () => {
  assert.equal(appShortcut(key('s', { meta: true }), true), 'save');
  assert.equal(appShortcut(key('s', { ctrl: true }), true), null);
  assert.equal(appShortcut(key('s', { ctrl: true }), false), 'save');
  assert.equal(appShortcut(key('s'), false), null);
});

test('shift and tab shortcuts', () => {
  assert.equal(appShortcut(key('T', { meta: true, shift: true }), true), 'train');
  assert.equal(appShortcut(key('<', { ctrl: true, shift: true }), false), 'repositorySettings');
  assert.equal(appShortcut(key('Tab', { ctrl: true }), true), 'nextTab');
  assert.equal(appShortcut(key('Tab', { ctrl: true, shift: true }), true), 'previousTab');
});

test('AltGr characters are typed, not shortcuts', () => {
  assert.equal(appShortcut(key('s', { ctrl: true, alt: true }), false), null);
  assert.equal(clipboardCommand(key('v', { ctrl: true, alt: true }), false), null);
});

test('clipboard commands', () => {
  assert.equal(clipboardCommand(key('c', { meta: true }), true), 'copy');
  assert.equal(clipboardCommand(key('x', { ctrl: true }), false), 'cut');
  assert.equal(clipboardCommand(key('v', { meta: true, shift: true }), true), null);
});

test('languages Monaco does not map', () => {
  assert.equal(languageFor('a/Cargo.toml'), 'toml');
  assert.equal(languageFor('Cargo.lock'), 'toml');
  assert.equal(languageFor('ui/app.slint'), 'slint');
  assert.equal(languageFor('src/main.rs'), null);
  assert.equal(languageFor('.gitignore'), null);
  assert.equal(languageFor('constructor'), null);
});
