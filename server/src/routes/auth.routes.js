import { Router } from 'express';
import jwt from 'jsonwebtoken';
import { pool } from '../config/db.js';
import { tierDisplayLabel } from '../config/models.js';
import { sha256Hex } from '../middlewares/auth.js';
import { verifyKeyRateLimit } from '../middlewares/rateLimit.js';
import { readDeviceHash, equalDeviceHash, deviceAuthError } from '../services/device.service.js';

const router = Router();

/**
 * POST /api/auth/verify-key
 * Body: { "accessKey": "...", "deviceToken": "<64 lowercase hex chars>" }
 * Also accepts access_key / device_token and the X-Device-Token header.
 * The first successful sign-in binds the key to this installation under a row lock.
 */
router.post('/verify-key', verifyKeyRateLimit, async (req, res) => {
  const rawKey = typeof req.body?.accessKey === 'string'
    ? req.body.accessKey
    : typeof req.body?.access_key === 'string'
      ? req.body.access_key
      : '';
  const accessKey = rawKey.trim();

  if (!accessKey || accessKey.length < 8) {
    return res.status(401).json({ error: 'Invalid Access Key.' });
  }

  const keyHash = sha256Hex(accessKey);

  let deviceHash;
  try {
    deviceHash = readDeviceHash(req, { allowBody: true });
  } catch (err) {
    return res.status(err.status).json({ error: err.message, code: err.code });
  }

  let conn;
  try {
    conn = await pool.getConnection();
    await conn.beginTransaction();
    const [rows] = await conn.execute(
      `SELECT id, key_prefix, owner_name, tier, status, max_requests, used_requests, expires_at,
              bound_device_hash, device_version
         FROM access_keys
        WHERE key_hash = ?
        LIMIT 1 FOR UPDATE`,
      [keyHash]
    );

    if (!rows.length) {
      throw deviceAuthError(401, 'INVALID_ACCESS_KEY', 'Invalid or unrecognized Access Key.');
    }

    const key = rows[0];
    if (key.status !== 'active') {
      throw deviceAuthError(401, 'INACTIVE_ACCESS_KEY', `Access Key is ${key.status}.`);
    }

    if (key.expires_at && new Date(key.expires_at).getTime() <= Date.now()) {
      throw deviceAuthError(401, 'EXPIRED_ACCESS_KEY', 'Access Key has expired.');
    }

    const unlimitedQuota = !Number.isFinite(key.max_requests) || key.max_requests <= 0;
    if (!unlimitedQuota && key.used_requests >= key.max_requests) {
      throw deviceAuthError(429, 'QUOTA_EXHAUSTED', 'Access Key đã sử dụng hết tổng hạn mức lượt yêu cầu.');
    }

    if (key.bound_device_hash && !equalDeviceHash(key.bound_device_hash, deviceHash)) {
      throw deviceAuthError(403, 'DEVICE_MISMATCH', 'This Access Key is already activated on another device.');
    }
    if (!key.bound_device_hash) {
      await conn.execute(
        `UPDATE access_keys SET bound_device_hash = ?, device_bound_at = UTC_TIMESTAMP(),
                device_version = device_version + 1 WHERE id = ?`,
        [deviceHash, key.id],
      );
      key.device_version += 1;
    }

    const ttlSeconds = Number(process.env.JWT_TTL_SECONDS || 900);
    if (!Number.isSafeInteger(ttlSeconds) || ttlSeconds <= 0) throw new Error('Invalid JWT TTL.');
    const nowEpoch = Math.floor(Date.now() / 1000);
    const expiresAt = nowEpoch + ttlSeconds;

    const token = jwt.sign(
      { keyId: key.id, tier: key.tier, deviceHash, deviceVersion: key.device_version },
      process.env.JWT_SECRET,
      { algorithm: 'HS256', expiresIn: ttlSeconds }
    );

    const remainingRequests = unlimitedQuota
      ? 999_999_999
      : Math.max(0, key.max_requests - key.used_requests);
    const planLabel = tierDisplayLabel(key.tier);

    await conn.commit();
    return res.json({
      token,
      jwt_token: token,
      expires_at: expiresAt,
      tier: key.tier,
      plan: planLabel,
      ownerName: key.owner_name,
      maxRequests: key.max_requests,
      usedRequests: key.used_requests,
      remainingRequests,
    });
  } catch (err) {
    if (conn) {
      try { await conn.rollback(); } catch { /* Keep the original error. */ }
    }
    if (err.status && err.code) return res.status(err.status).json({ error: err.message, code: err.code });
    return res.status(500).json({ error: 'Unable to verify Access Key right now.' });
  } finally {
    conn?.release();
  }
});

export default router;
