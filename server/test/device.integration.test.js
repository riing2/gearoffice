import 'dotenv/config';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import crypto from 'node:crypto';
import { readFile } from 'node:fs/promises';
import express from 'express';
import mysql from 'mysql2/promise';
import jwt from 'jsonwebtoken';

test('one-key-one-device authentication against an isolated MySQL database', { skip: process.env.RUN_MYSQL_TESTS !== '1' }, async (t) => {
  const database = `gearoffice_device_test_${process.pid}_${crypto.randomBytes(5).toString('hex')}`;
  const admin = await mysql.createConnection({
    host: process.env.DB_HOST || 'localhost', port: Number(process.env.DB_PORT || 3306),
    user: process.env.DB_USER || 'root', password: process.env.DB_PASSWORD ?? '', multipleStatements: true,
  });
  let pool;
  let server;
  let created = false;
  t.after(async () => {
    if (server) await new Promise((resolve) => server.close(resolve));
    if (pool) await pool.end();
    if (created && /^gearoffice_device_test_\d+_[a-f0-9]{10}$/.test(database)) {
      await admin.query(`DROP DATABASE ${mysql.escapeId(database)}`);
    }
    await admin.end();
  });
  await admin.query(`CREATE DATABASE ${mysql.escapeId(database)}`);
  created = true;
  process.env.DB_NAME = database;
  process.env.JWT_SECRET = crypto.randomBytes(32).toString('hex');
  process.env.ADMIN_SECRET = crypto.randomBytes(32).toString('hex');
  const schema = (await readFile(new URL('../schema.sql', import.meta.url), 'utf8'))
    .replaceAll('`gearoffice_ai`', mysql.escapeId(database));
  await admin.query(schema);
  ({ pool } = await import('../src/config/db.js'));
  const { ensureDeviceBindingSchema } = await import('../src/config/device-schema.js');
  // Also exercise the upgrade path from an existing pre-device database, twice.
  await pool.query('ALTER TABLE access_keys DROP COLUMN bound_device_hash, DROP COLUMN device_bound_at, DROP COLUMN device_version');
  await ensureDeviceBindingSchema();
  await ensureDeviceBindingSchema();

  const { default: authRoutes } = await import('../src/routes/auth.routes.js');
  const { default: adminRoutes } = await import('../src/routes/admin.routes.js');
  const { requireAuth, sha256Hex } = await import('../src/middlewares/auth.js');
  const app = express();
  app.set('trust proxy', 'loopback');
  app.use(express.json());
  app.use('/api/auth', authRoutes);
  app.use('/api/admin', adminRoutes);
  app.post('/protected', requireAuth, (req, res) => res.json({ tier: req.auth.tier }));
  server = await new Promise((resolve) => { const listener = app.listen(0, '127.0.0.1', () => resolve(listener)); });
  const baseUrl = `http://127.0.0.1:${server.address().port}`;
  const deviceA = crypto.randomBytes(32).toString('hex');
  const deviceB = crypto.randomBytes(32).toString('hex');
  let requestNumber = 0;

  async function request(path, { body = {}, device, token, isAdmin = false } = {}) {
    const headers = { 'Content-Type': 'application/json', 'X-Forwarded-For': `203.0.113.${++requestNumber}` };
    if (device !== undefined) headers['X-Device-Token'] = device;
    if (token) headers.Authorization = `Bearer ${token}`;
    if (isAdmin) headers['X-Admin-Secret'] = process.env.ADMIN_SECRET;
    const response = await fetch(`${baseUrl}${path}`, { method: 'POST', headers, body: JSON.stringify(body) });
    return { status: response.status, body: await response.json() };
  }
  async function createKey({ status = 'active', max = 10, used = 0, expires = null } = {}) {
    const raw = `GEAR-TEST-${crypto.randomBytes(18).toString('hex')}`;
    const [result] = await pool.execute(
      `INSERT INTO access_keys (key_hash, key_prefix, owner_name, tier, status, max_requests, used_requests, expires_at)
       VALUES (?, 'GEAR-TEST', 'Device test fixture', 'basic', ?, ?, ?, ?)`,
      [sha256Hex(raw), status, max, used, expires],
    );
    return { id: result.insertId, raw };
  }
  async function state(id) {
    const [rows] = await pool.execute('SELECT bound_device_hash, device_version, used_requests FROM access_keys WHERE id = ?', [id]);
    return rows[0];
  }
  const activate = (key, device) => request('/api/auth/verify-key', { body: { access_key: key.raw }, device });

  await t.test('missing or malformed device credentials cannot activate a key', async () => {
    const key = await createKey();
    assert.equal((await activate(key)).body.code, 'DEVICE_REQUIRED');
    assert.equal((await activate(key, 'public-machine-id')).body.code, 'INVALID_DEVICE_TOKEN');
    assert.equal((await state(key.id)).bound_device_hash, null);
  });

  await t.test('the first device binds permanently; another device cannot activate or reuse its JWT', async () => {
    const key = await createKey();
    const first = await activate(key, deviceA);
    assert.equal(first.status, 200);
    assert.equal((await activate(key, deviceB)).body.code, 'DEVICE_MISMATCH');
    assert.equal((await activate(key, deviceA)).status, 200);
    assert.equal((await state(key.id)).device_version, 1);
    assert.equal((await request('/protected', { token: first.body.token, device: deviceA })).status, 200);
    assert.equal((await request('/protected', { token: first.body.token, device: deviceB })).status, 403);
    assert.equal((await request('/protected', { token: first.body.token })).body.code, 'DEVICE_REQUIRED');
    const claims = jwt.decode(first.body.token);
    assert.equal((await request('/protected', { token: first.body.token, device: claims.deviceHash })).status, 403);
    assert.equal(JSON.stringify(first.body).includes(deviceA), false);
    assert.equal((await state(key.id)).used_requests, 0);
  });

  await t.test('simultaneous activation from two devices has exactly one winner', async () => {
    const key = await createKey();
    const results = await Promise.all([activate(key, deviceA), activate(key, deviceB)]);
    assert.deepEqual(results.map((result) => result.status).sort(), [200, 403]);
    assert.equal((await state(key.id)).device_version, 1);
  });

  await t.test('invalid, revoked, expired, and exhausted keys cannot acquire a device binding', async () => {
    for (const options of [{ status: 'revoked' }, { expires: new Date(Date.now() - 60000) }, { max: 1, used: 1 }]) {
      const key = await createKey(options);
      assert.notEqual((await activate(key, deviceA)).status, 200);
      assert.equal((await state(key.id)).bound_device_hash, null);
    }
    assert.equal((await activate({ raw: 'GEAR-NONEXISTENT' }, deviceA)).status, 401);
  });

  await t.test('legacy JWTs cannot bypass device binding', async () => {
    const key = await createKey();
    const token = jwt.sign({ keyId: key.id, tier: 'basic' }, process.env.JWT_SECRET, { expiresIn: 60 });
    assert.equal((await request('/protected', { token, device: deviceA })).body.code, 'DEVICE_REAUTH_REQUIRED');
  });

  await t.test('only admin can reset binding; reset invalidates tokens and permits a new device', async () => {
    const key = await createKey();
    const first = await activate(key, deviceA);
    const path = `/api/admin/keys/${key.id}/reset-device`;
    assert.equal((await request(path)).status, 401);
    assert.equal((await request(path, { isAdmin: true })).status, 200);
    assert.equal((await request('/protected', { token: first.body.token, device: deviceA })).status, 401);
    const second = await activate(key, deviceB);
    assert.equal(second.status, 200);
    assert.equal((await activate(key, deviceA)).status, 403);
    assert.equal((await request('/protected', { token: second.body.token, device: deviceB })).status, 200);
    assert.equal((await state(key.id)).used_requests, 0);
  });

  await t.test('reset and rebind to the same device still invalidates its old JWT', async () => {
    const key = await createKey();
    const first = await activate(key, deviceA);
    await request(`/api/admin/keys/${key.id}/reset-device`, { isAdmin: true });
    const second = await activate(key, deviceA);
    assert.equal(second.status, 200);
    assert.equal((await request('/protected', { token: first.body.token, device: deviceA })).status, 401);
    assert.equal((await request('/protected', { token: second.body.token, device: deviceA })).status, 200);
  });

  await t.test('a JWT signing failure rolls back the first binding', async () => {
    const key = await createKey();
    const secret = process.env.JWT_SECRET;
    process.env.JWT_SECRET = '';
    try {
      assert.equal((await activate(key, deviceA)).status, 500);
      assert.equal((await state(key.id)).bound_device_hash, null);
    } finally {
      process.env.JWT_SECRET = secret;
    }
  });
});
