import 'dotenv/config';
import { pool } from '../src/config/db.js';
import { ensureDeviceBindingSchema } from '../src/config/device-schema.js';

try {
  await ensureDeviceBindingSchema();
  console.log('Device binding schema is ready. Existing keys and quotas are preserved.');
} catch (err) {
  console.error('Migration failed:', err.code || 'database error');
  process.exitCode = 1;
} finally {
  await pool.end();
}
