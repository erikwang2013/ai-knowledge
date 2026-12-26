//! 数据库备份（`db_backup`）、上传目录备份（`uploads_backup`）与备份校验（`backup_verify`）。
//!
//! 数据库流程：解析 `[db] dsn` → 跑 `mysqldump --single-transaction` → 落盘
//! `{dir}/backup_<时间戳>.sql` + `.sha256` → 按 `[backup] keep` 清理旧份 →
//! 配置 `[backup] mirror_dir` 时复制镜像副本（含校验）。
//! 上传目录：`tar --create --gzip` 打包 `{upload_dir}`（排除 backups / exports / *.part）
//! → `uploads_<时间戳>.tar.gz` + `.sha256` → 清理 / 镜像。
//! 校验：`backup_verify` 校验最新备份存在、非空、sha256 一致、年龄未超上限；失败通过
//! 现有 Webhook 配置发 `backup.failed` 事件（见 `notify::emit`）。
//!
//! 恢复步骤见 `docs/operations.md`「备份与恢复」。
use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::time::Duration;

mod files;
#[cfg(test)]
mod tests;
mod uploads;
mod verify;

/// mysqldump 的硬超时：一小时。全库 dump 通常分钟级，超过这条线基本是库被锁死 /
/// 客户端挂住 —— 必须收掉，否则备份任务会一直占着 `Busy` 闸，后续调度全被跳过。
pub(super) const DUMP_TIMEOUT: Duration = Duration::from_secs(3600);

/// `[db] dsn` 解析结果（mysqldump 需要的五项）。
#[derive(Debug, PartialEq)]
pub struct Dsn {
    pub user: String,
    pub password: String,
    pub host: String,
    pub port: u16,
    pub db: String,
}

/// 解析 `mysql://user:pass@host[:port]/db[?params]`。
/// 凭据按 install.sh `urlenc` 的约定做百分号解码（口令里的 `% @ : / # ? & +`
/// 在 conf 里是编码形态；这是 install.sh 与 DSN 解析之间的契约）。
pub fn parse_dsn(dsn: &str) -> Result<Dsn, String> {
    let rest = dsn
        .trim()
        .strip_prefix("mysql://")
        .ok_or("DSN 必须以 mysql:// 开头")?;
    let rest = rest.split('?').next().unwrap_or(rest);
    let (userinfo, host_db) = rest
        .rsplit_once('@')
        .ok_or("DSN 缺少凭据（应为 user:pass@host/db）")?;
    let (host_port, db) = host_db.split_once('/').ok_or("DSN 缺少库名")?;
    if db.is_empty() {
        return Err("DSN 库名为空".into());
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .map_err(|_| format!("DSN 端口非法: {p:?}"))?,
        ),
        None => (host_port, 3306),
    };
    if host.is_empty() {
        return Err("DSN 主机为空".into());
    }
    let (user, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
    Ok(Dsn {
        user: decode(user)?,
        password: decode(password)?,
        host: host.to_string(),
        port,
        db: db.to_string(),
    })
}

/// 百分号解码；报错不回显凭据（消息会进 job_log 在前端展示）。
fn decode(s: &str) -> Result<String, String> {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map(|c| c.into_owned())
        .map_err(|e| {
            format!(
                "DSN 凭据不是合法 UTF-8（% 编码坏了？）：第 {} 字节处不合法",
                e.valid_up_to() + 1
            )
        })
}

/// 备份目录：`[backup] dir` 非空用它，否则 `{upload_dir}/backups`。
pub fn backup_dir(upload_dir: &str, dir: &str) -> PathBuf {
    let dir = dir.trim();
    if dir.is_empty() {
        Path::new(upload_dir).join("backups")
    } else {
        PathBuf::from(dir)
    }
}

/// 残留临时文件的统一年龄线（上传断点/半成品与中断的备份共用）：24 小时。
pub(crate) const TEMP_MAX_AGE_SECS: u64 = 24 * 3600;

/// 超过年龄线才算残留；读不到 mtime / mtime 在未来一律当新，宁可多留一轮。
pub(crate) fn is_stale(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|mtime| mtime.elapsed().ok())
        .is_some_and(|age| age.as_secs() >= TEMP_MAX_AGE_SECS)
}

/// 任务体：dump → 落盘 → 校验文件 → 清理旧份 → 镜像。
pub async fn run(state: AppState) -> Result<String, String> {
    let cfg = &state.cfg;
    let dsn = parse_dsn(&cfg.db_dsn)?;
    let dir = backup_dir(&cfg.upload_dir, &cfg.backup_dir);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("建备份目录 {} 失败: {e}", dir.display()))?;
    let stale_parts = files::clean_stale_parts(&dir);

    let name = format!(
        "backup_{}.sql",
        chrono::Local::now().format("%Y%m%d_%H%M%S")
    );
    let final_path = dir.join(&name);
    let tmp = dir.join(format!("{name}.part"));
    {
        let _f = files::create_private_file(&tmp)?;
    }

    let mut cmd = tokio::process::Command::new("mysqldump");
    cmd.arg(format!("--host={}", dsn.host))
        .arg(format!("--port={}", dsn.port))
        .arg(format!("--user={}", dsn.user))
        .arg("--single-transaction")
        .arg("--no-tablespaces")
        .arg(format!("--result-file={}", tmp.display()))
        .arg(&dsn.db)
        .env("MYSQL_PWD", &dsn.password)
        .stdin(std::process::Stdio::null());
    let out = match run_dump(cmd, DUMP_TIMEOUT).await {
        Ok(out) => out,
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
    };
    if !out.status.success() {
        let _ = tokio::fs::remove_file(&tmp).await;
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "mysqldump 退出码 {:?}: {}",
            out.status.code(),
            tail(&stderr)
        ));
    }
    let size = files::file_size(&tmp).inspect_err(|_e| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    if size == 0 {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err("mysqldump 产出空文件，按失败处理".into());
    }
    if let Err(e) = std::fs::rename(&tmp, &final_path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("改名 {} 失败: {e}", final_path.display()));
    }

    let final_clone = final_path.clone();
    let hash = tokio::task::spawn_blocking(move || files::write_checksum(&final_clone))
        .await
        .map_err(|e| format!("校验任务失败: {e}"))??;
    let dir_clone = dir.clone();
    let keep = cfg.backup_keep.max(1) as usize;
    let removed = tokio::task::spawn_blocking(move || {
        files::prune_matching(&dir_clone, "backup_", ".sql", keep)
    })
    .await
    .map_err(|e| format!("清理任务失败: {e}"))??;

    let mirror = cfg.backup_mirror_dir.trim();
    let mirror_msg = if mirror.is_empty() {
        "未配置镜像".to_string()
    } else {
        let src = final_path.clone();
        let mirror_path = PathBuf::from(mirror);
        let keep_copy = cfg.backup_keep.max(1) as usize;
        let n = tokio::task::spawn_blocking(move || {
            files::mirror_copy(&src, &mirror_path, "backup_", ".sql", keep_copy)
        })
        .await
        .map_err(|e| format!("镜像任务失败: {e}"))??;
        format!("已镜像到 {mirror}（清理旧份 {n} 份）")
    };
    Ok(format!(
        "备份 {name}（{size} 字节，sha256 {hash}）；清理旧备份 {removed} 份、残留临时文件 {stale_parts} 个；{mirror_msg}"
    ))
}

/// 跑子进程并强制超时（`kill_on_drop` 保证超时后杀掉子进程）。
pub(super) async fn run_cmd(
    mut cmd: tokio::process::Command,
    limit: Duration,
    label: &str,
) -> Result<std::process::Output, String> {
    cmd.kill_on_drop(true);
    match tokio::time::timeout(limit, cmd.output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(format!("执行 {label} 失败: {e}")),
        Err(_) => Err(format!(
            "{label} 超时：超过 {} 秒未完成，已终止",
            limit.as_secs()
        )),
    }
}

/// 兼容旧测试名：mysqldump 专用错误上下文。
async fn run_dump(
    cmd: tokio::process::Command,
    limit: Duration,
) -> Result<std::process::Output, String> {
    run_cmd(cmd, limit, "mysqldump").await
}

/// stderr 尾巴：整段进 msg 会被截到 255 字符，留结尾更有用。
pub(super) fn tail(s: &str) -> String {
    let t = s.trim();
    let chars: Vec<char> = t.chars().collect();
    chars[chars.len().saturating_sub(200)..].iter().collect()
}

async fn notify_on_err(
    state: &AppState,
    job: &'static str,
    res: Result<String, String>,
) -> Result<String, String> {
    if let Err(e) = &res {
        crate::notify::emit(
            state,
            crate::notify::EVENT_BACKUP_FAILED,
            serde_json::json!({ "job": job, "error": e }),
            None,
        );
    }
    res
}

/// `db_backup` 任务入口（失败时发 `backup.failed` Webhook 事件）。
pub async fn db_backup_job(state: AppState) -> Result<String, String> {
    let res = run(state.clone()).await;
    notify_on_err(&state, "db_backup", res).await
}

/// `uploads_backup` 任务入口。
pub async fn uploads_backup_job(state: AppState) -> Result<String, String> {
    let res = uploads::run(&state).await;
    notify_on_err(&state, "uploads_backup", res).await
}

/// `backup_verify` 任务入口。
pub async fn verify_job(state: AppState) -> Result<String, String> {
    let res = verify::run(&state).await;
    notify_on_err(&state, "backup_verify", res).await
}
