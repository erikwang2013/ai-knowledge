//! 上传目录备份（`uploads_backup`）：打包 `{upload_dir}` 为 tar.gz，包含校验与镜像。

use super::files::{self, create_private_file};
use super::{DUMP_TIMEOUT, backup_dir, run_cmd, tail};
use crate::state::AppState;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// `run` 入口：读取配置并执行上传目录备份。
pub async fn run(state: &AppState) -> Result<String, String> {
    let cfg = &state.cfg;
    if !cfg.backup_uploads {
        return Ok("backup.uploads=false，跳过上传目录备份".into());
    }
    let dir = backup_dir(&cfg.upload_dir, &cfg.backup_dir);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("建备份目录 {} 失败: {e}", dir.display()))?;
    let stale_parts = files::clean_stale_parts(&dir);
    let upload_dir = PathBuf::from(cfg.upload_dir.trim());
    let mut msg = archive_uploads(
        &upload_dir,
        &dir,
        &cfg.backup_mirror_dir,
        cfg.backup_keep.max(1) as usize,
    )
    .await?;
    msg.push_str(&format!("；清理残留临时文件 {stale_parts} 个"));
    Ok(msg)
}

/// 把 `upload_dir` 打成 tar.gz（排除 backups / exports / *.part），写校验文件并镜像。
pub(super) async fn archive_uploads(
    upload_dir: &Path,
    dir: &Path,
    mirror_dir: &str,
    keep: usize,
) -> Result<String, String> {
    if !upload_dir.is_dir() {
        return Ok(format!(
            "上传目录 {} 不存在，跳过上传目录备份",
            upload_dir.display()
        ));
    }
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("建备份目录 {} 失败: {e}", dir.display()))?;
    let src_canon = upload_dir
        .canonicalize()
        .map_err(|e| format!("解析上传目录 {} 失败: {e}", upload_dir.display()))?;
    let dir_canon = dir
        .canonicalize()
        .map_err(|e| format!("解析备份目录 {} 失败: {e}", dir.display()))?;
    if src_canon == dir_canon {
        return Err("备份目录不能与上传目录相同（会把备份自身打进包）".into());
    }
    let name = format!(
        "uploads_{}.tar.gz",
        chrono::Local::now().format("%Y%m%d_%H%M%S")
    );
    let final_path = dir.join(&name);
    let tmp = dir.join(format!("{name}.part"));
    let _ = create_private_file(&tmp)?;

    let mut cmd = tokio::process::Command::new("tar");
    cmd.arg("--create")
        .arg("--gzip")
        .arg("--file")
        .arg(&tmp)
        .arg("--exclude=./backups")
        .arg("--exclude=./exports")
        .arg("--exclude=*.part");
    if let Some(rel) = relative_inside(&src_canon, &dir_canon) {
        cmd.arg(format!("--exclude=./{rel}"));
    }
    let mirror_trim = mirror_dir.trim();
    if !mirror_trim.is_empty() {
        let mirror_path = PathBuf::from(mirror_trim);
        if let Ok(m) = mirror_path.canonicalize() {
            if m == src_canon {
                return Err("备份镜像目录不能与上传目录相同".into());
            }
            if let Some(rel) = relative_inside(&src_canon, &m) {
                cmd.arg(format!("--exclude=./{rel}"));
            }
        }
    }
    cmd.arg("-C").arg(upload_dir).arg(".");
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let out = run_cmd(cmd, DUMP_TIMEOUT, "tar").await?;
    if !out.status.success() {
        let _ = tokio::fs::remove_file(&tmp).await;
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "tar 退出码 {:?}: {}",
            out.status.code(),
            tail(&stderr)
        ));
    }
    let size = files::file_size(&tmp).inspect_err(|_e| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    if size == 0 {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err("上传目录 tar 产出空文件，按失败处理".into());
    }
    let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    std::fs::rename(&tmp, &final_path)
        .map_err(|e| format!("改名 {} 失败: {e}", final_path.display()))?;

    let final_clone = final_path.clone();
    let hash = tokio::task::spawn_blocking(move || files::write_checksum(&final_clone))
        .await
        .map_err(|e| format!("校验任务失败: {e}"))??;
    let dir_clone = dir.to_path_buf();
    let removed = tokio::task::spawn_blocking(move || {
        files::prune_matching(&dir_clone, "uploads_", ".tar.gz", keep)
    })
    .await
    .map_err(|e| format!("清理任务失败: {e}"))??;

    let mirror_msg = if mirror_trim.is_empty() {
        "未配置镜像".to_string()
    } else {
        let src = final_path.clone();
        let mirror_path = PathBuf::from(mirror_trim);
        let keep_copy = keep;
        let n = tokio::task::spawn_blocking(move || {
            files::mirror_copy(&src, &mirror_path, "uploads_", ".tar.gz", keep_copy)
        })
        .await
        .map_err(|e| format!("镜像任务失败: {e}"))??;
        format!("已镜像到 {}（清理旧份 {n} 份）", mirror_trim)
    };
    Ok(format!(
        "上传目录备份 {name}（{size} 字节，sha256 {hash}）；清理旧备份 {removed} 份；{mirror_msg}"
    ))
}

/// target 在 base 内时返回相对路径（`/` 分隔、无前导 `./`），用于 tar 排除自身。
fn relative_inside(base: &Path, target: &Path) -> Option<String> {
    let rel = target.strip_prefix(base).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}
