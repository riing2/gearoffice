import mysql from 'mysql2/promise';

/**
 * MySQL Connection Pool for `gearoffice_ai`.
 * Default local config: localhost:3306, user: root, password: "" (empty).
 */
export const pool = mysql.createPool({
  host: process.env.DB_HOST || 'localhost',
  port: Number(process.env.DB_PORT || 3306),
  user: process.env.DB_USER || 'root',
  password: process.env.DB_PASSWORD ?? '',
  database: process.env.DB_NAME || 'gearoffice_ai',
  waitForConnections: true,
  connectionLimit: 15,
  queueLimit: 0,
  enableKeepAlive: true,
  keepAliveInitialDelay: 10000,
  charset: 'utf8mb4',
});

/**
 * Verifies database connectivity on server startup.
 */
export async function testDatabaseConnection() {
  const conn = await pool.getConnection();
  try {
    await conn.ping();
  } finally {
    conn.release();
  }
}
