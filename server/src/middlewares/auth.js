import crypto from "node:crypto";
import jwt from "jsonwebtoken";
import { pool } from "../config/db.js";
import { readDeviceHash, equalDeviceHash } from "../services/device.service.js";

export function sha256Hex(value) {
  return crypto.createHash("sha256").update(value, "utf8").digest("hex");
}

/**
 * Verifies the Bearer JWT AND re-checks live status, tier, expiration, and quota in MySQL.
 * Requires the private installation token and the current binding version on every request.
 * If the key was revoked, expired, or exhausted since JWT issuance, returns 401/403 immediately
 * so `GearOffice.exe` wipes its cached session and re-locks the UI.
 */
export async function requireAuth(req, res, next) {
  const header = req.headers.authorization || "";
  const token = header.startsWith("Bearer ") ? header.slice(7).trim() : "";
  if (!token) {
    return res
      .status(401)
      .json({ error: "Missing Authorization Bearer token." });
  }

  let payload;
  try {
    payload = jwt.verify(token, process.env.JWT_SECRET, {
      algorithms: ["HS256"],
    });
  } catch {
    return res.status(401).json({ error: "Token expired or invalid." });
  }

  if (!payload || typeof payload !== "object" || !Number.isInteger(payload.keyId) ||
      !payload.deviceHash || !Number.isSafeInteger(payload.deviceVersion)) {
    return res.status(401).json({ error: "Device-bound sign-in required. Please sign in again.", code: "DEVICE_REAUTH_REQUIRED" });
  }
  let deviceHash;
  try {
    deviceHash = readDeviceHash(req);
  } catch (err) {
    return res.status(err.status).json({ error: err.message, code: err.code });
  }
  if (!equalDeviceHash(payload.deviceHash, deviceHash)) {
    return res.status(403).json({ error: "Session belongs to another device.", code: "DEVICE_MISMATCH" });
  }

  try {
    const [rows] = await pool.execute(
      `SELECT id, key_prefix, owner_name, tier, status, max_requests, used_requests, expires_at,
              bound_device_hash, device_version
         FROM access_keys
        WHERE id = ?
        LIMIT 1`,
      [payload.keyId],
    );

    if (!rows.length) {
      return res.status(401).json({ error: "Access Key no longer exists." });
    }

    const key = rows[0];
    if (!equalDeviceHash(key.bound_device_hash, deviceHash) || key.device_version !== payload.deviceVersion) {
      return res.status(401).json({ error: "Device binding changed. Please sign in again.", code: "DEVICE_BINDING_CHANGED" });
    }
    if (key.status !== "active") {
      return res.status(401).json({ error: `Access Key is ${key.status}.` });
    }

    if (key.expires_at && new Date(key.expires_at).getTime() <= Date.now()) {
      await pool.execute(
        `UPDATE access_keys SET status = 'expired' WHERE id = ?`,
        [key.id],
      );
      return res.status(401).json({ error: "Access Key has expired." });
    }

    const unlimitedQuota = !Number.isFinite(key.max_requests) || key.max_requests <= 0;
    if (!unlimitedQuota && key.used_requests >= key.max_requests) {
      return res
        .status(429)
        .json({
          error: "Access Key đã sử dụng hết tổng hạn mức lượt yêu cầu.",
          code: "QUOTA_EXHAUSTED",
        });
    }

    req.auth = {
      keyId: key.id,
      keyPrefix: key.key_prefix,
      ownerName: key.owner_name,
      tier: key.tier,
      unlimitedQuota,
      maxRequests: key.max_requests,
      usedRequests: key.used_requests,
      remainingRequests: unlimitedQuota ? 999_999_999 : Math.max(0, key.max_requests - key.used_requests),
    };
    return next();
  } catch {
    return res.status(500).json({ error: "Authentication check failed." });
  }
}

/**
 * Timing-safe `x-admin-secret` guard for `/api/admin/*` endpoints.
 */
export function requireAdmin(req, res, next) {
  const expected = process.env.ADMIN_SECRET || "";
  const provided =
    typeof req.headers["x-admin-secret"] === "string"
      ? req.headers["x-admin-secret"]
      : "";
  if (!expected || !provided) {
    return res.status(401).json({ error: "Admin authentication required." });
  }
  const a = Buffer.from(provided, "utf8");
  const b = Buffer.from(expected, "utf8");
  if (a.length !== b.length || !crypto.timingSafeEqual(a, b)) {
    return res.status(403).json({ error: "Invalid admin secret." });
  }
  return next();
}
