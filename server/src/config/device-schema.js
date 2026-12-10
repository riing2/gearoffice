import { pool } from './db.js';

/** Additive and idempotent migration; existing keys bind on their next sign-in. */
export async function ensureDeviceBindingSchema(db = pool) {
  const columns = {
    bound_device_hash: 'CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL DEFAULT NULL',
    device_bound_at: 'DATETIME NULL DEFAULT NULL',
    device_version: 'INT UNSIGNED NOT NULL DEFAULT 0',
  };
  const [rows] = await db.execute(
    `SELECT COLUMN_NAME FROM information_schema.columns
      WHERE table_schema = DATABASE() AND table_name = 'access_keys'`,
  );
  const existing = new Set(rows.map((row) => row.COLUMN_NAME));
  for (const [name, definition] of Object.entries(columns)) {
    if (existing.has(name)) continue;
    try {
      await db.query(`ALTER TABLE access_keys ADD COLUMN ${name} ${definition}`);
    } catch (err) {
      // Another server process may have applied this same migration concurrently.
      if (err.code !== 'ER_DUP_FIELDNAME') throw err;
    }
  }
}
