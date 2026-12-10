import 'dotenv/config';
import crypto from 'node:crypto';
import { pool } from '../src/config/db.js';
import { isValidTier } from '../src/config/models.js';
import { sha256Hex } from '../src/middlewares/auth.js';

/**
 * CLI tool to quickly create a new GearOffice Access Key in MySQL.
 *
 * Usage:
 *   node scripts/create-key.js "<OwnerName>" [basic|vip|promax] [maxRequests] [daysValid]
 *
 * Examples:
 *   node scripts/create-key.js "Nguyen Van A" basic 500
 *   node scripts/create-key.js "Tran Thi B" vip 5000 365
 *   node scripts/create-key.js "Cong Ty XYZ" promax 50000 365
 */
async function main() {
  const [, , ownerNameArg, tierArg = 'basic', maxReqArg = '500', daysArg] = process.argv;

  if (!ownerNameArg) {
    console.error('Usage: node scripts/create-key.js "<OwnerName>" [basic|vip|promax] [maxRequests] [daysValid]');
    process.exit(1);
  }

  const ownerName = ownerNameArg.trim();
  const tier = tierArg.trim().toLowerCase();
  const maxRequests = Number(maxReqArg);
  const daysValid = daysArg ? Number(daysArg) : null;

  if (!isValidTier(tier)) {
    console.error(`Invalid tier "${tier}". Must be one of: basic, vip, promax.`);
    process.exit(1);
  }
  if (!Number.isInteger(maxRequests) || maxRequests <= 0) {
    console.error('maxRequests must be a positive integer.');
    process.exit(1);
  }

  const expiresAt = daysValid && Number.isFinite(daysValid) && daysValid > 0
    ? new Date(Date.now() + daysValid * 24 * 60 * 60 * 1000)
    : null;

  const tag = tier === 'promax' ? 'PROMAX' : tier === 'vip' ? 'VIP' : 'BASIC';
  const fullKey = `GEAR-${tag}-${crypto.randomBytes(18).toString('base64url')}`;
  const prefix = fullKey.slice(0, 18);
  const hash = sha256Hex(fullKey);

  try {
    const [result] = await pool.execute(
      `INSERT INTO access_keys (key_hash, key_prefix, owner_name, tier, status, max_requests, expires_at)
       VALUES (?, ?, ?, ?, 'active', ?, ?)`,
      [hash, prefix, ownerName, tier, maxRequests, expiresAt]
    );

    console.log('');
    console.log('=== GearOffice Access Key Created ===');
    console.log(`  ID           : ${result.insertId}`);
    console.log(`  Owner        : ${ownerName}`);
    console.log(`  Tier         : ${tier.toUpperCase()}`);
    console.log(`  Max Requests : ${maxRequests}`);
    console.log(`  Expires At   : ${expiresAt ? expiresAt.toISOString() : 'Never'}`);
    console.log(`  Access Key   : ${fullKey}`);
    console.log('=====================================');
    console.log('Save this Access Key now! Only its SHA-256 hash is stored in MySQL.');
    console.log('Device policy: this key will bind to the first GearOffice installation that activates it.');
  } catch (err) {
    console.error('Failed to insert Access Key into MySQL:', err.message);
    process.exitCode = 1;
  } finally {
    await pool.end();
  }
}

main();
