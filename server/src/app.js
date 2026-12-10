import 'dotenv/config';
import express from 'express';
import helmet from 'helmet';
import { pool, testDatabaseConnection } from './config/db.js';
import { ensureDeviceBindingSchema } from './config/device-schema.js';
import { getTierModelMap } from './config/models.js';
import { resolveChatRateLimit } from './middlewares/rateLimit.js';
import authRoutes from './routes/auth.routes.js';
import chatRoutes from './routes/chat.routes.js';
import adminRoutes from './routes/admin.routes.js';

const PORT = Number(process.env.PORT || 8787);
const HOST = process.env.HOST || '127.0.0.1';

if (!process.env.JWT_SECRET || process.env.JWT_SECRET.length < 16) {
  console.error('FATAL: JWT_SECRET must be set in server/.env (at least 16 characters).');
  process.exit(1);
}

const app = express();
app.disable('x-powered-by');
// Nginx connects locally; use its forwarded client IP for per-IP rate limits.
app.set('trust proxy', 'loopback');
app.use(helmet());

// Limit JSON payloads to 5mb to prevent server RAM exhaustion from huge Excel/Word pastes.
app.use(express.json({ limit: '5mb' }));

function getPublicRateLimitSummary() {
  const limits = {
    basic: resolveChatRateLimit('basic'),
    vip: resolveChatRateLimit('vip'),
    promax: resolveChatRateLimit('promax'),
  };
  return {
    chatRateLimitEnabled: limits.basic > 0 || limits.vip > 0 || limits.promax > 0,
    limits,
  };
}

// Health check endpoint (no sensitive info exposed)
app.get('/health', (_req, res) => {
  res.json({
    status: 'ok',
    service: 'gearoffice-ai-server',
    rateLimit: getPublicRateLimitSummary(),
  });
});

// Routes
app.use('/api/auth', authRoutes);
app.use('/api/v1', chatRoutes);
app.use('/api/admin', adminRoutes);

// Standardized JSON error handler (including Payload Too Large 413)
app.use((err, _req, res, _next) => {
  if (err?.type === 'entity.too.large') {
    return res.status(413).json({ error: 'Payload exceeds the 5MB limit.' });
  }
  return res.status(500).json({ error: 'Internal server error.' });
});

async function start() {
  try {
    await testDatabaseConnection();
    await ensureDeviceBindingSchema();
    const models = getTierModelMap();
    const rl = getPublicRateLimitSummary();
    const server = app.listen(PORT, HOST, () => {
      console.log(`GearOffice AI Server listening on http://${HOST}:${PORT}`);
      console.log(`  MySQL   : ${process.env.DB_HOST || 'localhost'}:${process.env.DB_PORT || 3306}/${process.env.DB_NAME || 'gearoffice_ai'}`);
      console.log(`  Basic   : ${models.basic.provider}:${models.basic.model}`);
      console.log(`  VIP     : ${models.vip.provider}:${models.vip.model}`);
      console.log(`  ProMax  : ${models.promax.provider}:${models.promax.model}`);
      console.log(`  RateLim : ${rl.chatRateLimitEnabled ? `basic=${rl.limits.basic}, vip=${rl.limits.vip}, promax=${rl.limits.promax} req/min` : 'DISABLED (unlimited burst)'}`);
    });

    // Keep long-running SSE streams alive across Nginx + Node 22 HTTP timeouts.
    server.keepAliveTimeout = 65_000;
    server.headersTimeout = 70_000;
    server.requestTimeout = 0;

    let shuttingDown = false;
    const shutdown = (signalName) => {
      if (shuttingDown) return;
      shuttingDown = true;
      console.log(`Received ${signalName}, shutting down GearOffice AI Server cleanly...`);
      server.close(async () => {
        try {
          await pool.end();
        } catch (err) {
          console.error('Error closing MySQL pool:', err.message);
        } finally {
          process.exit(0);
        }
      });
      setTimeout(() => process.exit(1), 10_000).unref();
    };

    process.on('SIGINT', () => shutdown('SIGINT'));
    process.on('SIGTERM', () => shutdown('SIGTERM'));
  } catch (err) {
    console.error('FATAL: Failed to connect to MySQL:', err.message);
    process.exit(1);
  }
}

start();
