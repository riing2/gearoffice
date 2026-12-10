import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  isVerifyKeyRateLimitEnabled,
  resolveChatRateLimit,
  shouldSkipChatRateLimit,
} from '../src/middlewares/rateLimit.js';
import { streamAiCompletion } from '../src/services/ai.service.js';

function restoreEnv(t, keys) {
  const saved = new Map();
  for (const key of keys) {
    saved.set(key, process.env[key]);
    delete process.env[key];
  }
  t.after(() => {
    for (const [key, value] of saved.entries()) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  });
}

test('rate limiting is disabled by default even when env flags are omitted', (t) => {
  restoreEnv(t, [
    'CHAT_RATE_LIMIT_ENABLED',
    'VERIFY_KEY_RATE_LIMIT_ENABLED',
    'RATE_LIMIT_BASIC',
    'RATE_LIMIT_VIP',
    'RATE_LIMIT_PROMAX',
  ]);
  assert.equal(resolveChatRateLimit('basic'), 0);
  assert.equal(resolveChatRateLimit('vip'), 0);
  assert.equal(resolveChatRateLimit('promax'), 0);
  assert.equal(shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: {} }), true);
  assert.equal(isVerifyKeyRateLimitEnabled(), false);
});

test('opt-in CHAT_RATE_LIMIT_ENABLED=true uses multi-step Agent friendly defaults (120 / 300 / 600)', (t) => {
  restoreEnv(t, [
    'CHAT_RATE_LIMIT_ENABLED',
    'RATE_LIMIT_BASIC',
    'RATE_LIMIT_VIP',
    'RATE_LIMIT_PROMAX',
  ]);
  process.env.CHAT_RATE_LIMIT_ENABLED = 'true';
  assert.equal(resolveChatRateLimit('basic'), 120);
  assert.equal(resolveChatRateLimit('vip'), 300);
  assert.equal(resolveChatRateLimit('promax'), 600);
});

test('CHAT_RATE_LIMIT_ENABLED=false disables rate limiting across all tiers', (t) => {
  restoreEnv(t, [
    'CHAT_RATE_LIMIT_ENABLED',
    'RATE_LIMIT_BASIC',
    'RATE_LIMIT_VIP',
    'RATE_LIMIT_PROMAX',
  ]);
  process.env.CHAT_RATE_LIMIT_ENABLED = 'false';
  process.env.RATE_LIMIT_BASIC = '10';
  assert.equal(resolveChatRateLimit('basic'), 0);
  assert.equal(resolveChatRateLimit('vip'), 0);
  assert.equal(resolveChatRateLimit('promax'), 0);
  assert.equal(shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: {} }), true);
});

test('per-tier limit of 0 disables rate limiting for that tier cleanly', (t) => {
  restoreEnv(t, ['CHAT_RATE_LIMIT_ENABLED', 'RATE_LIMIT_BASIC', 'RATE_LIMIT_VIP']);
  process.env.CHAT_RATE_LIMIT_ENABLED = 'true';
  process.env.RATE_LIMIT_BASIC = '0';
  process.env.RATE_LIMIT_VIP = '250';
  assert.equal(resolveChatRateLimit('basic'), 0);
  assert.equal(resolveChatRateLimit('vip'), 250);
  assert.equal(shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: {} }), true);
  assert.equal(shouldSkipChatRateLimit({ auth: { tier: 'vip' }, body: {} }), false);
});

test('follow-up agentStep > 0 bypasses per-minute burst throttling while step 0 is checked', (t) => {
  restoreEnv(t, ['CHAT_RATE_LIMIT_ENABLED', 'RATE_LIMIT_BASIC']);
  process.env.CHAT_RATE_LIMIT_ENABLED = 'true';
  process.env.RATE_LIMIT_BASIC = '120';

  assert.equal(
    shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: { agentStep: 0 } }),
    false,
  );
  assert.equal(
    shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: { agentStep: 1 } }),
    true,
  );
  assert.equal(
    shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: { agent_step: 6 } }),
    true,
  );
  // Out-of-bounds fake step numbers are NOT allowed to bypass throttling.
  assert.equal(
    shouldSkipChatRateLimit({ auth: { tier: 'basic' }, body: { agentStep: 99 } }),
    false,
  );
});

test('streamAiCompletion automatically retries transient upstream 429 and 503 responses', async (t) => {
  restoreEnv(t, ['DEEPSEEK_API_KEY', 'DEEPSEEK_BASE_URL', 'AI_TIMEOUT_MS', 'AI_RETRY_BASE_MS']);
  process.env.DEEPSEEK_API_KEY = 'test-deepseek-key';
  process.env.AI_RETRY_BASE_MS = '1';

  let calls = 0;
  t.mock.method(globalThis, 'fetch', async () => {
    calls += 1;
    if (calls === 1) {
      return new Response('rate limited', { status: 429, headers: { 'retry-after': '0' } });
    }
    if (calls === 2) {
      return new Response('temporarily unavailable', { status: 503 });
    }
    return new Response(
      'data: {"choices":[{"delta":{"content":"Thành công sau retry"}}]}\n\n' +
      'data: [DONE]\n\n',
    );
  });

  const chunks = [];
  for await (const chunk of streamAiCompletion({
    provider: 'deepseek',
    model: 'deepseek-chat',
    prompt: 'Kiểm tra retry',
  })) {
    if (chunk?.type === 'delta') chunks.push(chunk.text);
  }
  assert.equal(calls, 3);
  assert.equal(chunks.join(''), 'Thành công sau retry');
});
