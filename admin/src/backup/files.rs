//! 备份文件工具：sha256 校验、镜像复制、旧份清理、临时残留清理。

use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

pub(super) const CHECKSUM_SUFFIX: &str = ".sha256";

fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(CHECKSUM_SUFFIX);
    PathBuf::from(name)
}

pub(super) fn create_private_file(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("创建 {} 失败: {e}", path.display()))
}

pub(super) fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("打开 {} 失败: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(crate::util::hex_lower(&hasher.finalize()))
}

/// 计算文件 sha256 并写同名 `.sha256` 文件（0600，先写 `.part` 再改名）。
pub(super) fn write_checksum(path: &Path) -> Result<String, String> {
    let digest = sha256_file(path)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("非法备份文件名: {}", path.display()))?;
    let sidecar = sidecar_path(path);
    let tmp = sidecar.with_extension("sha256.part");
    let content = format!("{digest}  {name}\n");
    {
        let mut f = create_private_file(&tmp)?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("写校验文件 {} 失败: {e}", tmp.display()))?;
        f.sync_all()
            .map_err(|e| format!("同步校验文件 {} 失败: {e}", tmp.display()))?;
    }
    std::fs::rename(&tmp, &sidecar)
        .map_err(|e| format!("改名校验文件 {} 失败: {e}", sidecar.display()))?;
    Ok(digest)
}

pub(super) fn expected_checksum(path: &Path) -> Result<String, String> {
    let sidecar = sidecar_path(path);
    let raw = std::fs::read_to_string(&sidecar)
        .map_err(|e| format!("读校验文件 {} 失败: {e}", sidecar.display()))?;
    let Some(token) = raw.split_whitespace().next() else {
        return Err(format!("校验文件 {} 为空", sidecar.display()));
    };
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("校验文件 {} 格式非法", sidecar.display()));
    }
    Ok(token.to_ascii_lowercase())
}

/// 校验文件 sha256 与 `.sha256` 是否一致；返回计算出的 digest（小写 hex）。
pub(super) fn verify_checksum(path: &Path) -> Result<String, String> {
    let expected = expected_checksum(path)?;
    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(format!(
            "备份校验失败 {}: 期望 {expected}，实际 {actual}",
            path.display()
        ));
    }
    Ok(actual)
}

/// 列出目录内匹配前缀/后缀的普通文件，按文件名升序（文件名带时间戳）。
pub(super) fn matching_files(dir: &Path, prefix: &str, suffix: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(suffix))
        })
        .collect();
    files.sort();
    files
}

pub(super) fn latest_matching(dir: &Path, prefix: &str, suffix: &str) -> Option<PathBuf> {
    matching_files(dir, prefix, suffix).pop()
}

/// 删最旧的备份并连带删除同名 `.sha256`，保最新 `keep` 份；非匹配文件不碰。
pub(super) fn prune_matching(
    dir: &Path,
    prefix: &str,
    suffix: &str,
    keep: usize,
) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let files = matching_files(dir, prefix, suffix);
    if files.len() <= keep {
        return Ok(0);
    }
    let mut removed = 0;
    for path in &files[..files.len() - keep] {
        match std::fs::remove_file(path) {
            Ok(_) => {
                removed += 1;
                let sidecar = sidecar_path(path);
                if sidecar.exists()
                    && let Err(e) = std::fs::remove_file(&sidecar)
                {
                    tracing::warn!("删旧校验文件 {} 失败: {e}", sidecar.display());
                }
            }
            Err(e) => tracing::warn!("删旧备份 {} 失败: {e}", path.display()),
        }
    }
    Ok(removed)
}

/// 删备份目录里中断的 `.part` 残留（backup_* / uploads_* 开头、`.part` 结尾），
/// 只收超过 24 小时的：正在跑的 dump/tar 是分钟级，清理不能碰。
pub(super) fn clean_stale_parts(dir: &Path) -> usize {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!("读备份目录 {} 失败（跳过临时文件清理）: {e}", dir.display());
            return 0;
        }
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_part_file(&path) || !super::is_stale(&path) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(_) => removed += 1,
            Err(e) => tracing::warn!("删残留备份 {} 失败: {e}", path.display()),
        }
    }
    removed
}

fn is_part_file(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        (n.starts_with("backup_") || n.starts_with("uploads_")) && n.ends_with(".part")
    })
}

pub(super) fn file_age_secs(path: &Path) -> Result<u64, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("读 {} 元数据失败: {e}", path.display()))?;
    let modified = meta
        .modified()
        .map_err(|e| format!("读 {} 修改时间失败: {e}", path.display()))?;
    Ok(modified.elapsed().map(|d| d.as_secs()).unwrap_or(0))
}

pub(super) fn file_size(path: &Path) -> Result<u64, String> {
    std::fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| format!("读 {} 元数据失败: {e}", path.display()))
}

/// 把一份已校验的备份复制到镜像目录（`.part` → 改名 → 校验），并清理镜像旧份。
pub(super) fn mirror_copy(
    src: &Path,
    mirror_dir: &Path,
    prefix: &str,
    suffix: &str,
    keep: usize,
) -> Result<usize, String> {
    let src_digest = verify_checksum(src)?;
    let src_dir = src.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(mirror_dir)
        .map_err(|e| format!("建备份镜像目录 {} 失败: {e}", mirror_dir.display()))?;
    let same = match (src_dir.canonicalize(), mirror_dir.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same {
        return Err(format!(
            "备份镜像目录 {} 与备份目录相同，镜像未生效",
            mirror_dir.display()
        ));
    }
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("非法备份文件名: {}", src.display()))?;
    let dst = mirror_dir.join(name);
    let tmp = mirror_dir.join(format!("{name}.part"));
    {
        let mut input =
            File::open(src).map_err(|e| format!("打开源备份 {} 失败: {e}", src.display()))?;
        let mut output = create_private_file(&tmp)?;
        std::io::copy(&mut input, &mut output)
            .map_err(|e| format!("复制备份到 {} 失败: {e}", tmp.display()))?;
        output
            .sync_all()
            .map_err(|e| format!("同步镜像备份 {} 失败: {e}", tmp.display()))?;
    }
    let copied_digest = sha256_file(&tmp)?;
    if copied_digest != src_digest {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "镜像备份校验不一致 {}: 源 {src_digest}，副本 {copied_digest}",
            tmp.display()
        ));
    }
    std::fs::rename(&tmp, &dst).map_err(|e| format!("改名镜像备份 {} 失败: {e}", dst.display()))?;
    write_checksum(&dst)?;
    prune_matching(mirror_dir, prefix, suffix, keep)
}
