// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 平台账号与组织表 DDL（admin 启动与测试共用）。
//!
//! 唯一键与索引直接写在表定义里：MySQL 没有 `CREATE [UNIQUE] INDEX IF NOT EXISTS`，
//! 而 `CREATE TABLE IF NOT EXISTS` 本身幂等，整段可以重复执行。

/// 全部新表的建表 DDL（幂等）。
pub fn statements() -> Vec<&'static str> {
    vec![
        "CREATE TABLE IF NOT EXISTS user_account (
           id BIGINT NOT NULL,
           username VARCHAR(64) NOT NULL DEFAULT '',
           password_hash VARCHAR(255) NOT NULL DEFAULT '',
           nickname VARCHAR(64) NOT NULL DEFAULT '',
           status TINYINT NOT NULL DEFAULT 1,
           token_version BIGINT NOT NULL DEFAULT 0,
           last_login_at DATETIME NULL,
           created_at DATETIME NOT NULL,
           updated_at DATETIME NOT NULL,
           PRIMARY KEY (id),
           UNIQUE KEY uk_user_username (username)
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS org (
           id BIGINT NOT NULL,
           kind TINYINT NOT NULL DEFAULT 0,
           name VARCHAR(128) NOT NULL DEFAULT '',
           owner_user_id BIGINT NOT NULL DEFAULT 0,
           status TINYINT NOT NULL DEFAULT 1,
           monthly_token_quota BIGINT NOT NULL DEFAULT 0,
           default_chat_model_id BIGINT NOT NULL DEFAULT 0,
           default_retrieval_config TEXT NOT NULL,
           created_at DATETIME NOT NULL,
           updated_at DATETIME NOT NULL,
           PRIMARY KEY (id),
           KEY idx_org_owner (owner_user_id)
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS org_member (
           id BIGINT NOT NULL,
           org_id BIGINT NOT NULL,
           user_id BIGINT NOT NULL,
           role VARCHAR(16) NOT NULL DEFAULT 'member',
           created_at DATETIME NOT NULL,
           PRIMARY KEY (id),
           UNIQUE KEY uk_org_member (org_id, user_id),
           KEY idx_org_member_user (user_id)
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS org_invite (
           id BIGINT NOT NULL,
           org_id BIGINT NOT NULL,
           code VARCHAR(64) NOT NULL DEFAULT '',
           role VARCHAR(16) NOT NULL DEFAULT 'member',
           created_by BIGINT NOT NULL DEFAULT 0,
           expires_at DATETIME NULL,
           used_count INT NOT NULL DEFAULT 0,
           max_uses INT NOT NULL DEFAULT 0,
           status TINYINT NOT NULL DEFAULT 1,
           created_at DATETIME NOT NULL,
           PRIMARY KEY (id),
           UNIQUE KEY uk_org_invite_code (code)
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE IF NOT EXISTS app_login_log (
           id BIGINT NOT NULL,
           user_id BIGINT NOT NULL DEFAULT 0,
           username VARCHAR(64) NOT NULL DEFAULT '',
           status TINYINT NOT NULL DEFAULT 0,
           reason VARCHAR(64) NOT NULL DEFAULT '',
           ip VARCHAR(45) NOT NULL DEFAULT '',
           user_agent VARCHAR(255) NOT NULL DEFAULT '',
           created_at DATETIME NOT NULL,
           PRIMARY KEY (id),
           KEY idx_app_login_username (username, created_at)
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    ]
}
