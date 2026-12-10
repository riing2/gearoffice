import crypto from 'node:crypto';
import { Router } from 'express';
import { pool } from '../config/db.js';
import { isValidTier } from '../config/models.js';
import { requireAdmin, sha256Hex } from '../middlewares/auth.js';
import { resetDeviceBinding } from '../services/device.service.js';

const router = Router();
router.use(requireAdmin);

function generateAccessKey(tier) {
  const tag = tier === 'promax' ? 'PROMAX' : tier === 'vip' ? 'VIP' : 'BASIC';
  const rand = crypto.randomBytes(18).toString('base64url');
  const fullKey = `GEAR-${tag}-${rand}`;
  const prefix = fullKey.slice(0, 18);
  return { fullKey, prefix, hash: sha256Hex(fullKey) };
}

/**
 * GET /api/admin/keys
 * Lists all Access Keys (never exposes raw keys or hashes).
 */
router.get('/keys', async (_req, res) => {
  try {
    const [rows] = await pool.execute(
      `SELECT id, key_prefix, owner_name, tier, status, max_requests, used_requests, expires_at, created_at,
              (bound_device_hash IS NOT NULL) AS deviceBound, device_bound_at
         FROM access_keys
        ORDER BY id DESC`
    );
    return res.json({ keys: rows });
  } catch {
    return res.status(500).json({ error: 'Failed to list Access Keys.' });
  }
});

/**
 * POST /api/admin/keys
 * Body: { ownerName, tier = "basic", maxRequests = 500, expiresAt = null }
 * Returns the plain-text Access Key ONCE upon creation.
 */
router.post('/keys', async (req, res) => {
  const ownerName = typeof req.body?.ownerName === 'string' ? req.body.ownerName.trim() : '';
  const tier = typeof req.body?.tier === 'string' ? req.body.tier.trim().toLowerCase() : 'basic';
  const maxRequests = Number(req.body?.maxRequests ?? 500);
  const expiresAt = req.body?.expiresAt ? new Date(req.body.expiresAt) : null;

  if (!ownerName || ownerName.length > 100) {
    return res.status(400).json({ error: 'ownerName is required (1-100 chars).' });
  }
  if (!isValidTier(tier)) {
    return res.status(400).json({ error: 'tier must be one of: basic, vip, promax.' });
  }
  if (!Number.isInteger(maxRequests) || maxRequests < 0) {
    return res.status(400).json({ error: 'maxRequests must be 0 (unlimited) or a positive integer.' });
  }
  if (expiresAt && Number.isNaN(expiresAt.getTime())) {
    return res.status(400).json({ error: 'expiresAt must be a valid ISO date string.' });
  }

  const { fullKey, prefix, hash } = generateAccessKey(tier);

  try {
    const [result] = await pool.execute(
      `INSERT INTO access_keys (key_hash, key_prefix, owner_name, tier, status, max_requests, expires_at)
       VALUES (?, ?, ?, ?, 'active', ?, ?)`,
      [hash, prefix, ownerName, tier, maxRequests, expiresAt]
    );

    return res.status(201).json({
      id: result.insertId,
      accessKey: fullKey,
      keyPrefix: prefix,
      ownerName,
      tier,
      maxRequests,
      expiresAt,
      notice: 'Store this Access Key securely now; it cannot be retrieved again.',
    });
  } catch {
    return res.status(500).json({ error: 'Failed to create Access Key.' });
  }
});

/**
 * PATCH /api/admin/keys/:id/tier
 * Body: { tier: "basic" | "vip" | "promax", maxRequests?: number }
 */
router.patch('/keys/:id/tier', async (req, res) => {
  const id = Number(req.params.id);
  const tier = typeof req.body?.tier === 'string' ? req.body.tier.trim().toLowerCase() : '';
  const maxRequests = req.body?.maxRequests !== undefined ? Number(req.body.maxRequests) : null;

  if (!Number.isInteger(id) || id <= 0) {
    return res.status(400).json({ error: 'Invalid key id.' });
  }
  if (!isValidTier(tier)) {
    return res.status(400).json({ error: 'tier must be one of: basic, vip, promax.' });
  }
  if (maxRequests !== null && (!Number.isInteger(maxRequests) || maxRequests < 0)) {
    return res.status(400).json({ error: 'maxRequests must be 0 (unlimited) or a positive integer.' });
  }

  try {
    const [result] = maxRequests !== null
      ? await pool.execute(`UPDATE access_keys SET tier = ?, max_requests = ? WHERE id = ?`, [tier, maxRequests, id])
      : await pool.execute(`UPDATE access_keys SET tier = ? WHERE id = ?`, [tier, id]);

    if (result.affectedRows === 0) {
      return res.status(404).json({ error: 'Access Key not found.' });
    }
    return res.json({ id, tier, ...(maxRequests !== null ? { maxRequests } : {}), updated: true });
  } catch {
    return res.status(500).json({ error: 'Failed to update key tier.' });
  }
});

/**
 * PATCH /api/admin/keys/:id/revoke
 * Immediately revokes the key; active GearOffice.exe clients will get 401 on next request.
 */
router.patch('/keys/:id/revoke', async (req, res) => {
  const id = Number(req.params.id);
  if (!Number.isInteger(id) || id <= 0) {
    return res.status(400).json({ error: 'Invalid key id.' });
  }

  try {
    const [result] = await pool.execute(`UPDATE access_keys SET status = 'revoked' WHERE id = ?`, [id]);
    if (result.affectedRows === 0) {
      return res.status(404).json({ error: 'Access Key not found.' });
    }
    return res.json({ id, status: 'revoked' });
  } catch {
    return res.status(500).json({ error: 'Failed to revoke Access Key.' });
  }
});

/** Explicit admin action: allow the next device to bind; invalidate all previous JWTs. */
router.post('/keys/:id/reset-device', async (req, res) => {
  const id = Number(req.params.id);
  if (!Number.isSafeInteger(id) || id <= 0) return res.status(400).json({ error: 'Invalid key id.' });
  try {
    if (!await resetDeviceBinding(pool, id)) return res.status(404).json({ error: 'Access Key not found.' });
    return res.json({ id, deviceBound: false, notice: 'Previous sessions invalidated. The next successful sign-in will bind this key.' });
  } catch {
    return res.status(500).json({ error: 'Failed to reset device binding.' });
  }
});

export default router;
