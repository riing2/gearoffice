-- ============================================================================
-- GearOffice AI Proxy Server - MySQL Schema (gearoffice_ai)
-- Charset: utf8mb4 (full Unicode / Vietnamese / Emoji support)
-- ============================================================================

CREATE DATABASE IF NOT EXISTS `gearoffice_ai`
  CHARACTER SET utf8mb4
  COLLATE utf8mb4_unicode_ci;

USE `gearoffice_ai`;

CREATE TABLE IF NOT EXISTS `access_keys` (
  `id`            INT AUTO_INCREMENT PRIMARY KEY,
  `key_hash`      VARCHAR(64) NOT NULL UNIQUE COMMENT 'SHA-256 hex digest of Access Key (never plain-text)',
  `key_prefix`    VARCHAR(20) NOT NULL COMMENT 'Visible prefix for Admin identification (e.g. GEAR-VIP-a1b2)',
  `owner_name`    VARCHAR(100) NOT NULL COMMENT 'Customer or user display name',
  `tier`          ENUM('basic', 'vip', 'promax') NOT NULL DEFAULT 'basic' COMMENT 'Subscription tier',
  `status`        ENUM('active', 'revoked', 'expired') NOT NULL DEFAULT 'active' COMMENT 'Current key state',
  `max_requests`  INT NOT NULL DEFAULT 500 COMMENT 'Total request quota for this key',
  `used_requests` INT NOT NULL DEFAULT 0 COMMENT 'Requests consumed so far',
  `expires_at`    DATETIME NULL DEFAULT NULL COMMENT 'Optional expiration timestamp (UTC)',
  `bound_device_hash` CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL DEFAULT NULL,
  `device_bound_at` DATETIME NULL DEFAULT NULL,
  `device_version` INT UNSIGNED NOT NULL DEFAULT 0,
  `created_at`    TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  INDEX `idx_status_tier` (`status`, `tier`),
  INDEX `idx_owner_name` (`owner_name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
