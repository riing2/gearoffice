/**
 * 3-Tier Model Configuration & Downgrade/Upgrade Guard.
 *
 * Hierarchy: basic (0) < vip (1) < promax (2).
 * Clients may request a lower `preferredMode` (e.g. a `promax` key choosing `basic` for speed),
 * but requesting a tier HIGHER than the key's authorized tier is strictly blocked (403 Forbidden).
 */

export const TIER_ORDER = Object.freeze({
  basic: 0,
  vip: 1,
  promax: 2,
});

export const VALID_TIERS = Object.freeze(["basic", "vip", "promax"]);

export function isValidTier(tier) {
  return (
    typeof tier === "string" &&
    Object.prototype.hasOwnProperty.call(TIER_ORDER, tier)
  );
}

/**
 * Parses a `.env` model string such as:
 *   - `gemini-2.5-flash`     -> { provider: 'gemini', model: 'gemini-2.5-flash' }
 *   - `gemini:gemini-2.5-pro`-> { provider: 'gemini', model: 'gemini-2.5-pro' }
 *   - `openai:gpt-4.1`       -> { provider: 'openai', model: 'gpt-4.1' }
 *   - `deepseek:deepseek-v4-pro` -> { provider: 'deepseek', model: 'deepseek-v4-pro' }
 */
function parseModelSpec(rawSpec, fallbackModel) {
  const value = rawSpec?.trim() || fallbackModel;
  const separator = value.indexOf(":");
  if (separator !== -1) {
    const provider = value.slice(0, separator).toLowerCase();
    const model = value.slice(separator + 1).trim();
    if (!["deepseek", "openai", "gemini"].includes(provider) || !model) {
      throw new Error("Invalid model configuration. Use deepseek:<model>, gemini:<model>, or openai:<model>.");
    }
    return { provider, model };
  }
  return { provider: value.startsWith("deepseek-") ? "deepseek" : "gemini", model: value };
}

/**
 * Returns the live tier-to-model mapping loaded from `.env`.
 */
export function getTierModelMap() {
  return {
    basic: parseModelSpec(process.env.MODEL_BASIC, "deepseek:deepseek-flash"),
    vip: parseModelSpec(process.env.MODEL_VIP, "deepseek:deepseek-v4-pro"),
    promax: parseModelSpec(process.env.MODEL_PROMAX, "deepseek:deepseek-v4-pro"),
  };
}

/**
 * Resolves the effective model for an authenticated key's `keyTier` and optional `preferredMode`.
 * Throws an error with `status = 403` if the client attempts to escalate above its paid tier.
 */
export function resolveModelForRequest(keyTier, preferredMode) {
  if (!isValidTier(keyTier)) {
    const err = new Error("Invalid key tier.");
    err.status = 403;
    throw err;
  }

  let effectiveTier = keyTier;
  if (
    preferredMode !== undefined &&
    preferredMode !== null &&
    preferredMode !== ""
  ) {
    const requested = String(preferredMode).trim().toLowerCase();
    if (!isValidTier(requested)) {
      const err = new Error(
        `Unsupported preferredMode '${requested}'. Expected: basic, vip, or promax.`,
      );
      err.status = 400;
      throw err;
    }
    if (TIER_ORDER[requested] > TIER_ORDER[keyTier]) {
      const err = new Error(
        `Access denied: your '${keyTier}' key cannot access '${requested}' tier models.`,
      );
      err.status = 403;
      throw err;
    }
    effectiveTier = requested;
  }

  const map = getTierModelMap();
  return {
    effectiveTier,
    ...map[effectiveTier],
  };
}

export function tierDisplayLabel(tier) {
  switch (tier) {
    case "promax":
      return "GearOffice ProMax";
    case "vip":
      return "GearOffice VIP";
    default:
      return "GearOffice Basic";
  }
}
