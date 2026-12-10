import crypto from 'node:crypto';

export function deviceAuthError(status, code, message) {
  return Object.assign(new Error(message), { status, code });
}

/** A private 256-bit installation credential, never a public machine ID or an IP. */
export function readDeviceHash(req, { allowBody = false } = {}) {
  const values = [req.headers['x-device-token']];
  if (allowBody) values.push(req.body?.deviceToken, req.body?.device_token);
  const provided = values.filter((value) => value !== undefined);
  if (!provided.length) {
    throw deviceAuthError(400, 'DEVICE_REQUIRED', 'A device token is required. Update GearOffice and sign in again.');
  }
  if (provided.some((value) => typeof value !== 'string' || !/^[a-f0-9]{64}$/.test(value))) {
    throw deviceAuthError(400, 'INVALID_DEVICE_TOKEN', 'Device token must be 64 lowercase hexadecimal characters.');
  }
  if (provided.some((value) => value !== provided[0])) {
    throw deviceAuthError(400, 'INVALID_DEVICE_TOKEN', 'Conflicting device tokens.');
  }
  return crypto.createHash('sha256').update(provided[0], 'utf8').digest('hex');
}

export function equalDeviceHash(left, right) {
  if (typeof left !== 'string' || typeof right !== 'string' ||
      !/^[a-f0-9]{64}$/.test(left) || !/^[a-f0-9]{64}$/.test(right)) return false;
  return crypto.timingSafeEqual(Buffer.from(left, 'hex'), Buffer.from(right, 'hex'));
}

export async function resetDeviceBinding(db, keyId) {
  const [result] = await db.execute(
    `UPDATE access_keys
        SET bound_device_hash = NULL, device_bound_at = NULL, device_version = device_version + 1
      WHERE id = ?`,
    [keyId],
  );
  return result.affectedRows > 0;
}
