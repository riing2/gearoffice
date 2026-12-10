import assert from 'node:assert/strict';
import { test } from 'node:test';
import { getTierModelMap, resolveModelForRequest } from '../src/config/models.js';

function setup(t) {
  for (const name of ['MODEL_BASIC', 'MODEL_VIP', 'MODEL_PROMAX']) {
    const value = process.env[name];
    delete process.env[name];
    t.after(() => { if (value === undefined) delete process.env[name]; else process.env[name] = value; });
  }
}

test('Basic defaults to DeepSeek Flash; VIP and ProMax default to V4 Pro', (t) => {
  setup(t);
  assert.deepEqual(getTierModelMap(), {
    basic: { provider: 'deepseek', model: 'deepseek-flash' },
    vip: { provider: 'deepseek', model: 'deepseek-v4-pro' },
    promax: { provider: 'deepseek', model: 'deepseek-v4-pro' },
  });
});

test('explicit and bare DeepSeek models coexist with existing providers', (t) => {
  setup(t);
  process.env.MODEL_BASIC = ' deepseek-flash ';
  process.env.MODEL_VIP = 'openai:custom-model';
  process.env.MODEL_PROMAX = 'gemini:gemini-2.5-pro';
  assert.deepEqual(getTierModelMap(), {
    basic: { provider: 'deepseek', model: 'deepseek-flash' },
    vip: { provider: 'openai', model: 'custom-model' },
    promax: { provider: 'gemini', model: 'gemini-2.5-pro' },
  });
});

test('whitespace uses defaults; empty model IDs and unknown providers are rejected', (t) => {
  setup(t);
  process.env.MODEL_BASIC = '   ';
  assert.equal(getTierModelMap().basic.provider, 'deepseek');
  for (const value of ['deepseek: ', 'unknown:model']) {
    process.env.MODEL_BASIC = value;
    assert.throws(() => getTierModelMap(), /Invalid model configuration/);
  }
});

test('tier guards still block escalation and permit selecting a lower tier', (t) => {
  setup(t);
  assert.throws(() => resolveModelForRequest('basic', 'vip'), { status: 403 });
  assert.throws(() => resolveModelForRequest('vip', 'promax'), { status: 403 });
  assert.throws(() => resolveModelForRequest('basic', 'unknown'), { status: 400 });
  assert.deepEqual(resolveModelForRequest('promax', 'basic'), {
    effectiveTier: 'basic', provider: 'deepseek', model: 'deepseek-flash',
  });
});
