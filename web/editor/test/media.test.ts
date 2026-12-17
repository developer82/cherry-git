import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sideText, sizeText, type Label } from '../src/media.ts';

const texts: Record<string, string> = {
  kilobytes: '{} KB', megabytes: '{} MB', before: 'Before', current: 'Current: {}', keepIncoming: 'Incoming',
};
const label: Label = (name, ...values) =>
  values.reduce((text, value) => text.replace('{}', value), texts[name] ?? name);

test('sizes use the unit that reads best', () => {
  assert.equal(sizeText(10, label), '0.1 KB');
  assert.equal(sizeText(1536, label), '1.5 KB');
  assert.equal(sizeText(43013, label), '42 KB');
  assert.equal(sizeText(3.25 * 1024 * 1024, label), '3.3 MB');
  assert.equal(sizeText(64 * 1024 * 1024, label), '64 MB');
});

test('versions are named, a lone one is not', () => {
  assert.equal(sideText({ role: 'before', name: '', file: null }, label), 'Before');
  assert.equal(sideText({ role: 'current', name: 'main', file: null }, label), 'Current: main');
  assert.equal(sideText({ role: 'incoming', name: '', file: null }, label), 'Incoming');
  assert.equal(sideText({ role: 'only', name: '', file: null }, label), '');
});
