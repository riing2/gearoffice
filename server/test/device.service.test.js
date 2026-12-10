import assert from 'node:assert/strict';
import { test } from 'node:test';
import crypto from 'node:crypto';
import { readDeviceHash, equalDeviceHash } from '../src/services/device.service.js';

const token = 'a'.repeat(64);
const hash = crypto.createHash('sha256').update(token).digest('hex');

test('device credentials must be private 256-bit tokens and are stored only as hashes', () => {
  assert.equal(readDeviceHash({ headers: { 'x-device-token': token } }), hash);
  assert.equal(readDeviceHash({ headers: {}, body: { device_token: token } }, { allowBody: true }), hash);
  assert.equal(readDeviceHash({ headers: {}, body: { deviceToken: token } }, { allowBody: true }), hash);
  assert.throws(() => readDeviceHash({ headers: {}, body: { deviceToken: token } }), { code: 'DEVICE_REQUIRED' });
  for (const value of ['', null, 42, ['a'.repeat(64)], 'machine-name', 'A'.repeat(64), 'a'.repeat(63)]) {
    assert.throws(() => readDeviceHash({ headers: { 'x-device-token': value } }), { code: 'INVALID_DEVICE_TOKEN' });
  }
  assert.throws(() => readDeviceHash({ headers: { 'x-device-token': token }, body: { deviceToken: 'b'.repeat(64) } }, { allowBody: true }), { code: 'INVALID_DEVICE_TOKEN' });
});

test('device hash comparison rejects absent, malformed, and mismatched bindings', () => {
  assert.equal(equalDeviceHash(hash, hash), true);
  for (const value of [null, undefined, '', 5, 'b'.repeat(64), 'z'.repeat(64), token.slice(1)]) {
    assert.equal(equalDeviceHash(hash, value), false);
    assert.equal(equalDeviceHash(value, hash), false);
  }
});
