//! 备份校验（`backup_verify`）：确认最新备份存在、非空、sha256 正确、未超龄，镜像同步。

use super::backup_dir;
use super::files;
use crate::state::AppState;
use std::path::Path;

pub async fn run(state: &AppState) -> Result<String, String> {
    let cfg = &state.cfg;
    if !cfg.backup_verify {
        return Ok("backup.verify=false，跳过备份校验".into());
    }
    let dir = backup_dir(&cfg.upload_dir, &cfg.backup_dir);
    let max_age_secs = cfg.backup_verify_max_age_hours.max(1) as u64 * 3600;
    let mut parts = Vec::new();
    let db = verify_one(
        &dir,
        &cfg.backup_mirror_dir,
        "backup_",
        ".sql",
        max_age_secs,
        "数据库备份",
    )?;
    parts.push(db);
    if cfg.backup_uploads {
        let up = verify_one(
            &dir,
            &cfg.backup_mirror_dir,
            "uploads_",
            ".tar.gz",
            max_age_secs,
            "上传目录备份",
        )?;
        parts.push(up);
    }
    Ok(parts.join("；"))
}

/// 校验一份最新备份；返回摘要（包含 sha256 与年龄）。镜像配置时同时校验镜像副本。
pub(super) fn verify_one(
    dir: &Path,
    mirror_dir: &str,
    prefix: &str,
    suffix: &str,
    max_age_secs: u64,
    label: &str,
) -> Result<String, String> {
    let path = files::latest_matching(dir, prefix, suffix).ok_or_else(|| {
        format!(
            "未找到{label}（目录 {}，匹配 {prefix}*{suffix}）",
            dir.display()
        )
    })?;
    let size = files::file_size(&path)?;
    if size == 0 {
        return Err(format!("{label}为空文件: {}", path.display()));
    }
    let digest = files::verify_checksum(&path)?;
    let age = files::file_age_secs(&path)?;
    if age > max_age_secs {
        return Err(format!(
            "最新{label}已过期：{}，年龄 {} 小时（上限 {} 小时）",
            path.display(),
            age / 3600,
            max_age_secs / 3600
        ));
    }
    let mirror = mirror_dir.trim();
    if !mirror.is_empty() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("非法备份文件名: {}", path.display()))?;
        let mirror_path = Path::new(mirror).join(name);
        if !mirror_path.is_file() {
            return Err(format!(
                "镜像目录缺少最新{label}: {}",
                mirror_path.display()
            ));
        }
        files::verify_checksum(&mirror_path)
            .map_err(|e| format!("镜像副本校验失败 {}: {e}", mirror_path.display()))?;
    }
    let msg = format!(
        "{label} {} 校验通过（{size} 字节，{} 小时前，sha256 {}…）",
        path.display(),
        age / 3600,
        &digest[..12.min(digest.len())]
    );
    Ok(if mirror.is_empty() {
        msg
    } else {
        format!("{msg}，镜像一致")
    })
}
