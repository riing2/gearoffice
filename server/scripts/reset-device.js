import 'dotenv/config';
import { pool } from '../src/config/db.js';
import { ensureDeviceBindingSchema } from '../src/config/device-schema.js';
import { resetDeviceBinding } from '../src/services/device.service.js';

const id = Number(process.argv[2]);
try {
  if (!Number.isSafeInteger(id) || id <= 0) {
    throw new Error('Usage: npm run reset-device -- <keyId>');
  }
  await ensureDeviceBindingSchema();
  if (!await resetDeviceBinding(pool, id)) throw new Error('Access Key not found.');
  console.log(`Key ${id}: device binding cleared and previous sessions invalidated.`);
} catch (err) {
  console.error(err.code || err.message);
  process.exitCode = 1;
} finally {
  await pool.end();
}
