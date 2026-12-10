import assert from 'node:assert/strict';
import { test } from 'node:test';
import { streamAiCompletion } from '../src/services/ai.service.js';

const options = { provider: 'deepseek', model: 'deepseek-v4-pro', prompt: 'Xin chào' };
const event = (content) => `data: ${JSON.stringify({ choices: [{ delta: { content } }] })}\r\n\r\n`;
async function collect(overrides = {}) {
  const chunks = [];
  for await (const chunk of streamAiCompletion({ ...options, ...overrides })) {
    if (typeof chunk === 'string') {
      chunks.push(chunk);
    } else if (chunk && chunk.type === 'delta' && typeof chunk.text === 'string') {
      chunks.push(chunk.text);
    }
  }
  return chunks.join('');
}

function setup(t) {
  for (const name of ['DEEPSEEK_API_KEY', 'DEEPSEEK_BASE_URL', 'CUSTOM_AI_API_KEY', 'CUSTOM_AI_BASE_URL', 'AI_TIMEOUT_MS']) {
    const value = process.env[name];
    delete process.env[name];
    t.after(() => { if (value === undefined) delete process.env[name]; else process.env[name] = value; });
  }
  process.env.DEEPSEEK_API_KEY = 'test-deepseek-key';
}

test('DeepSeek uses dedicated credentials, disables thinking, and preserves fragmented Vietnamese text', async (t) => {
  setup(t);
  process.env.CUSTOM_AI_API_KEY = 'other-provider-key';
  const bytes = new TextEncoder().encode(': keepalive\r\n\r\n' + event('Chào ') + event('bạn 👋') + 'data: [DONE]\r\n\r\n' + event('ignored'));
  let cancelled = false;
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    assert.equal(url, 'https://api.deepseek.com/chat/completions');
    assert.equal(init.headers.Authorization, 'Bearer test-deepseek-key');
    const body = JSON.parse(init.body);
    assert.equal(body.model, 'deepseek-v4-pro');
    assert.equal(body.stream, true);
    assert.deepEqual(body.thinking, { type: 'disabled' });
    assert.match(body.messages[1].content, /Xin chào/);
    return new Response(new ReadableStream({
      start(controller) { for (const byte of bytes) controller.enqueue(Uint8Array.of(byte)); },
      cancel() { cancelled = true; },
    }));
  });
  assert.equal(await collect(), 'Chào bạn 👋');
  assert.equal(cancelled, true);
});

test('streaming flushes the last event without a trailing newline', async (t) => {
  setup(t);
  t.mock.method(globalThis, 'fetch', async () => new Response(event('Cuối cùng').trimEnd()));
  assert.equal(await collect(), 'Cuối cùng');
});

test('multiline SSE data and reasoning-only frames do not leak reasoning into the answer', async (t) => {
  setup(t);
  t.mock.method(globalThis, 'fetch', async () => new Response(
    'data: {"choices":[{"delta":{"reasoning_content":"internal"}}]}\n\n' +
    'data: {"choices":\ndata: [{"delta":{"content":"Answer"}}]}\n\n' +
    'data: [DONE]\n\n',
  ));
  assert.equal(await collect(), 'Answer');
});

test('missing DeepSeek key fails locally without falling back to another provider', async (t) => {
  setup(t);
  delete process.env.DEEPSEEK_API_KEY;
  process.env.CUSTOM_AI_API_KEY = 'other-provider-key';
  const fetchMock = t.mock.method(globalThis, 'fetch', async () => { throw new Error('must not fetch'); });
  await assert.rejects(collect(), /DEEPSEEK_API_KEY/);
  assert.equal(fetchMock.mock.callCount(), 0);
});

test('HTTP provider errors discard the response body and do not expose its secrets', async (t) => {
  setup(t);
  t.mock.method(globalThis, 'fetch', async () => new Response('private upstream details', { status: 401 }));
  await assert.rejects(collect(), { message: 'Upstream AI provider returned HTTP 401.' });
});

test('SSE provider errors fail instead of silently completing', async (t) => {
  setup(t);
  t.mock.method(globalThis, 'fetch', async () => new Response('data: {"error":{"message":"private details"}}\n\n'));
  await assert.rejects(collect(), { message: 'Upstream AI provider reported a streaming error.' });
});

test('malformed provider events fail instead of dropping answer fragments', async (t) => {
  setup(t);
  t.mock.method(globalThis, 'fetch', async () => new Response('data: {broken}\n\n'));
  await assert.rejects(collect(), SyntaxError);
});

test('custom OpenAI-compatible providers keep their credentials and request shape', async (t) => {
  setup(t);
  process.env.CUSTOM_AI_BASE_URL = 'https://provider.example/v1/';
  process.env.CUSTOM_AI_API_KEY = 'custom-key';
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    assert.equal(url, 'https://provider.example/v1/chat/completions');
    assert.equal(init.headers.Authorization, 'Bearer custom-key');
    assert.equal(Object.hasOwn(JSON.parse(init.body), 'thinking'), false);
    return new Response(event('OK') + 'data: [DONE]\n\n');
  });
  assert.equal(await collect({ provider: 'openai', model: 'custom-model' }), 'OK');
});

test('client cancellation reaches the upstream request', async (t) => {
  setup(t);
  const controller = new AbortController();
  t.mock.method(globalThis, 'fetch', async (_url, init) => {
    controller.abort();
    init.signal.throwIfAborted();
  });
  await assert.rejects(collect({ signal: controller.signal }), { name: 'AbortError' });
});

test('timeout reaches the upstream request', async (t) => {
  setup(t);
  process.env.AI_TIMEOUT_MS = '10';
  t.mock.method(globalThis, 'fetch', (_url, init) => new Promise((_resolve, reject) => {
    const keepAlive = setTimeout(() => reject(new Error('timeout did not fire')), 1000);
    init.signal.addEventListener('abort', () => {
      clearTimeout(keepAlive);
      reject(init.signal.reason);
    }, { once: true });
  }));
  await assert.rejects(collect(), { name: 'TimeoutError' });
});

test('DeepSeek forwards multi-turn messages, puts runtimeContext in systemInstruction, and strips anomalous chip URLs', async (t) => {
  setup(t);
  t.mock.method(globalThis, 'fetch', async (_url, init) => {
    const body = JSON.parse(init.body);
    assert.equal(body.messages[0].role, 'system');
    assert.match(body.messages[0].content, /Ngày hiện tại \(OS\): 2026-12-08/);
    assert.match(body.messages[0].content, /gearoffice-tool-call/);
    assert.equal(body.messages[1].role, 'user');
    assert.equal(body.messages[1].content, 'Tên tôi là Nguyễn Văn A');
    assert.equal(body.messages[2].role, 'assistant');
    assert.equal(body.messages[2].content, 'Đã ghi nhận.');
    assert.equal(body.messages[3].role, 'user');
    assert.match(body.messages[3].content, /Điền tên vào đơn/);
    return new Response(
      event('Đã xử lý http://googleusercontent.com/immersive_entry_chip/0 xong!') + 'data: [DONE]\r\n\r\n',
    );
  });
  const out = await collect({
    documentKind: 'docx',
    prompt: 'Điền tên vào đơn',
    runtimeContext: 'Ngày hiện tại (OS): 2026-12-08',
    messages: [
      { role: 'user', content: 'Tên tôi là Nguyễn Văn A' },
      { role: 'assistant', content: 'Đã ghi nhận. http://googleusercontent.com/immersive_entry_chip/9' },
    ],
  });
  assert.equal(out.includes('immersive_entry_chip'), false);
  assert.match(out, /Đã xử lý/);
});
