import assert from 'node:assert/strict';
import test from 'node:test';
import { Early } from '../src/early.ts';

test('the latest early value is handed over once', () => {
  const early = new Early<number>();
  early.keep('a', 1);
  early.keep('a', 2);
  assert.equal(early.take('b'), undefined);
  assert.equal(early.take('a'), 2);
  assert.equal(early.take('a'), undefined);
});
