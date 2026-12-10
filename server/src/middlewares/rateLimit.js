import rateLimit from 'express-rate-limit';

function parseNonNegativeInt(raw, fallback) {
  if (raw === undefined || raw === null || String(raw).trim() === '') return fallback;
  const n = Number(raw);
  return Number.isFinite(n) ? Math.floor(n) : fallback;
}

/**
 * Resolves the effective per-minute chat rate limit for a tier.
 * Disabled by default (`0` = unlimited) so multi-step Agent turns and
 * high-frequency workflows are never blocked even if `.env` omits the flag.
 * Set `CHAT_RATE_LIMIT_ENABLED=true` explicitly to opt back in.
 */
export function resolveChatRateLimit(tier = 'basic') {
  const enabledFlag = String(process.env.CHAT_RATE_LIMIT_ENABLED ?? 'false').trim().toLowerCase();
  if (enabledFlag !== 'true' && enabledFlag !== '1' && enabledFlag !== 'on' && enabledFlag !== 'yes') {
    return 0;
  }
  switch (tier) {
    case 'promax':
      return Math.max(0, parseNonNegativeInt(process.env.RATE_LIMIT_PROMAX, 600));
    case 'vip':
      return Math.max(0, parseNonNegativeInt(process.env.RATE_LIMIT_VIP, 300));
    default:
      return Math.max(0, parseNonNegativeInt(process.env.RATE_LIMIT_BASIC, 120));
  }
}

/**
 * Returns true if the request should bypass per-minute chat burst throttling:
 * - Global or per-tier chat rate limiting disabled (`limit === 0`, the default).
 * - Internal follow-up step (`agentStep > 0` / `agent_step > 0`) of an already-admitted multi-step Agent turn.
 */
export function shouldSkipChatRateLimit(req) {
  const tier = req.auth?.tier || 'basic';
  if (resolveChatRateLimit(tier) <= 0) {
    return true;
  }
  const rawStep = req.body?.agentStep ?? req.body?.agent_step;
  const stepNum = Number(rawStep);
  if (Number.isInteger(stepNum) && stepNum > 0 && stepNum <= 24) {
    return true;
  }
  return false;
}

/**
 * Resolves whether per-IP verify-key rate limiting is enabled.
 * Disabled by default unless `VERIFY_KEY_RATE_LIMIT_ENABLED=true` is explicitly set.
 */
export function isVerifyKeyRateLimitEnabled() {
  const flag = String(process.env.VERIFY_KEY_RATE_LIMIT_ENABLED ?? 'false').trim().toLowerCase();
  return flag === 'true' || flag === '1' || flag === 'on' || flag === 'yes';
}

/**
 * Optional per-IP brute-force protection for POST /api/auth/verify-key.
 * Bypassed by default so legitimate clients never hit 429 during sign-in/re-auth.
 */
export const verifyKeyRateLimit = rateLimit({
  windowMs: 60 * 1000,
  skip: () => !isVerifyKeyRateLimitEnabled(),
  max: () => Math.max(10, parseNonNegativeInt(process.env.RATE_LIMIT_VERIFY_KEY, 120)),
  standardHeaders: true,
  legacyHeaders: false,
  message: {
    error: 'Quá nhiều lần xác thực Access Key. Vui lòng thử lại sau 1 phút.',
    code: 'VERIFY_RATE_LIMIT_EXCEEDED',
  },
});

/**
 * Dynamic per-tier Rate Limiter for authenticated AI chat requests.
 * Multi-step Agent friendly defaults (from `.env`):
 *   - CHAT_RATE_LIMIT_ENABLED=false disables chat rate limiting completely
 *   - RATE_LIMIT_BASIC  : default 120 req/min (set 0 for unlimited)
 *   - RATE_LIMIT_VIP    : default 300 req/min (set 0 for unlimited)
 *   - RATE_LIMIT_PROMAX : default 600 req/min (set 0 for unlimited)
 *   - Follow-up Agent steps (`agentStep > 0`) automatically bypass burst throttling.
 */
export const tieredChatRateLimit = rateLimit({
  windowMs: 60 * 1000,
  standardHeaders: true,
  legacyHeaders: false,
  skip: (req) => shouldSkipChatRateLimit(req),
  keyGenerator: (req) => (req.auth?.keyId ? `key:${req.auth.keyId}` : `ip:${req.ip}`),
  limit: (req) => {
    const tier = req.auth?.tier || 'basic';
    const resolved = resolveChatRateLimit(tier);
    return resolved > 0 ? resolved : 1_000_000;
  },
  handler: (req, res) => {
    const tier = req.auth?.tier || 'basic';
    const limit = resolveChatRateLimit(tier);
    const resetTime = req.rateLimit?.resetTime instanceof Date
      ? Math.max(1, Math.ceil((req.rateLimit.resetTime.getTime() - Date.now()) / 1000))
      : 30;
    res.setHeader('Retry-After', String(resetTime));
    return res.status(429).json({
      error: `Access Key gói '${tier}' tạm chạm giới hạn ${limit} lượt/phút. Vui lòng thử lại sau ${resetTime} giây.`,
      code: 'RATE_LIMIT_EXCEEDED',
      tier,
      limit,
      retryAfterSeconds: resetTime,
    });
  },
});
