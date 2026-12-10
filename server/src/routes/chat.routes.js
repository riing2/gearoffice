import { Router } from 'express';
import { pool } from '../config/db.js';
import { resolveModelForRequest } from '../config/models.js';
import { requireAuth } from '../middlewares/auth.js';
import { tieredChatRateLimit } from '../middlewares/rateLimit.js';
import { streamAiCompletion } from '../services/ai.service.js';

const router = Router();

/**
 * Shared SSE handler for:
 *   - POST /api/v1/ai/chat
 *   - POST /api/v1/gemini/chat (alias for GearOffice.exe)
 *
 * Security:
 * - Never logs `prompt` or `documentContext` to console.
 * - Blocks tier escalation (e.g. `basic` requesting `vip`/`promax` -> 403 Forbidden).
 * - Increments `used_requests + 1` in MySQL after streaming completes.
 */
async function handleChatStream(req, res) {
  const {
    action = 'ask',
    documentKind,
    document_kind,
    prompt = '',
    documentContext,
    context,
    runtimeContext,
    runtime_context,
    messages,
    tools,
    preferredMode,
    agentStep,
    agent_step,
  } = req.body || {};

  const parsedStep = Number(agentStep ?? agent_step ?? 0);
  const safeAgentStep = Number.isInteger(parsedStep) && parsedStep >= 0 ? parsedStep : 0;

  const safePrompt = typeof prompt === 'string' ? prompt : '';
  const safeContext = typeof documentContext === 'string'
    ? documentContext
    : typeof context === 'string'
      ? context
      : '';
  const safeRuntimeContext = typeof runtimeContext === 'string'
    ? runtimeContext
    : typeof runtime_context === 'string'
      ? runtime_context
      : '';
  const safeMessages = Array.isArray(messages) ? messages : [];
  const safeKind = typeof documentKind === 'string'
    ? documentKind
    : typeof document_kind === 'string'
      ? document_kind
      : 'docx';

  if (!safePrompt.trim() && !safeContext.trim()) {
    return res.status(400).json({ error: 'Either prompt or documentContext is required.' });
  }

  let resolved;
  try {
    resolved = resolveModelForRequest(req.auth.tier, preferredMode);
  } catch (err) {
    return res.status(err.status || 403).json({ error: err.message });
  }

  res.setHeader('Content-Type', 'text/event-stream; charset=utf-8');
  res.setHeader('Cache-Control', 'no-cache, no-transform');
  res.setHeader('Connection', 'keep-alive');
  res.setHeader('X-Accel-Buffering', 'no');
  res.flushHeaders?.();

  const controller = new AbortController();
  const onClose = () => controller.abort();
  res.once('close', onClose);
  // Keep SSE connection alive across Nginx/Cloudflare/WinHTTP during long DeepSeek tool or document steps.
  const heartbeat = setInterval(() => {
    if (!controller.signal.aborted && !res.destroyed && !res.writableEnded) {
      res.write(': keepalive\n\n');
    }
  }, 15_000);
  let emittedAny = false;
  try {
    const stream = streamAiCompletion({
      provider: resolved.provider,
      model: resolved.model,
      action: String(action),
      documentKind: safeKind,
      prompt: safePrompt,
      documentContext: safeContext,
      runtimeContext: safeRuntimeContext,
      messages: safeMessages,
      tools: Array.isArray(tools) ? tools : undefined,
      signal: controller.signal,
    });

    for await (const event of stream) {
      if (controller.signal.aborted) return;
      emittedAny = true;
      if (typeof event === 'string') {
        res.write(`data: ${JSON.stringify({ text: event, delta: event, tier: resolved.effectiveTier })}\n\n`);
      } else if (event?.type === 'delta' && event.text) {
        res.write(`data: ${JSON.stringify({ text: event.text, delta: event.text, tier: resolved.effectiveTier })}\n\n`);
      } else if (event?.type === 'tool_calls' && Array.isArray(event.tool_calls)) {
        res.write(`data: ${JSON.stringify({ tool_calls: event.tool_calls, finish_reason: event.finish_reason, tier: resolved.effectiveTier })}\n\n`);
      } else if (event?.type === 'reasoning_summary' && event.text) {
        res.write(`data: ${JSON.stringify({ reasoning_summary: event.text, tier: resolved.effectiveTier })}\n\n`);
      }
    }

    if (controller.signal.aborted) return;
    // Charge quota once per user prompt (agentStep === 0), not on every internal Agent tool step!
    if (emittedAny && safeAgentStep === 0 && !req.auth.unlimitedQuota) {
      await pool.execute(
        `UPDATE access_keys
            SET used_requests = used_requests + 1
          WHERE id = ? AND (max_requests <= 0 OR used_requests < max_requests)`,
        [req.auth.keyId]
      );
    }

    res.write('data: [DONE]\n\n');
    res.end();
  } catch (err) {
    console.error('[chat] stream error:', err?.message || err);
    if (res.destroyed || res.writableEnded) return;
    const rawMsg = typeof err?.message === 'string' ? err.message : '';
    const msg = rawMsg.includes('not configured')
      ? rawMsg
      : rawMsg.includes('HTTP 429')
        ? 'Máy chủ AI nguồn (DeepSeek) đang quá tải tạm thời. Vui lòng thử lại sau vài giây.'
        : 'Dịch vụ AI tạm thời gián đoạn. Vui lòng thử lại.';
    // Never leak internal API keys, model secrets, or stack traces to the client.
    res.write(`data: ${JSON.stringify({ error: msg })}\n\n`);
    res.write('data: [DONE]\n\n');
    res.end();
  } finally {
    clearInterval(heartbeat);
    res.off('close', onClose);
  }
}

router.post('/ai/chat', requireAuth, tieredChatRateLimit, handleChatStream);
router.post('/gemini/chat', requireAuth, tieredChatRateLimit, handleChatStream);

export default router;
