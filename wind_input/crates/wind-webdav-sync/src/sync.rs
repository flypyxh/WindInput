//! 同步核心：按方向名单筛选、按内容指纹判差异、按 B2 策略处理文件时间。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::client::{self, RemoteFile};
use crate::config::{
    ConfigPaths, SYNC_ROOT_DATA, SYNC_ROOT_DIYDATA, SYNC_ROOT_USERDATA, WebdavConfig,
    is_hard_excluded, load_config, root_for_rel,
};
use crate::glob::allowed;
use crate::state::{FileState, SyncState};

#[derive(Debug, Clone)]
pub struct LocalFile {
    pub sha: String,
    pub mtime: i64,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// 手动上传：不看时间，强制覆盖云端差异文件；本地 mtime 不动（B2）。
    Upload,
    /// 手动下载：不看时间，覆盖本地差异文件；本地 mtime 设为云端时间（B2）。
    Download,
    /// 自动同步：按状态表记录的时间，新覆盖旧。
    Auto,
}

#[derive(Debug, Default, Clone)]
pub struct SyncReport {
    pub uploaded: usize,
    pub downloaded: usize,
    pub unchanged: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

impl SyncReport {
    pub fn summary(&self) -> String {
        if self.errors.is_empty() {
            format!(
                "WebDAV 同步完成：上传 {}，下载 {}，无差异 {}，跳过 {}",
                self.uploaded, self.downloaded, self.unchanged, self.skipped
            )
        } else {
            format!(
                "WebDAV 同步完成：上传 {}，下载 {}，无差异 {}，跳过 {}，失败 {}（{}）",
                self.uploaded,
                self.downloaded,
                self.unchanged,
                self.skipped,
                self.errors.len(),
                self.errors[0]
            )
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Upload,
    Download,
    Unchanged,
    Skip,
}

/// 纯决策函数：给定单个相对路径的本地/云端指纹与状态表，决定动作。
/// `remote` 为 None 表示云端无此文件，`local` 为 None 表示本地无此文件。
pub fn decide(
    mode: SyncMode,
    local: Option<&LocalFile>,
    remote: Option<&RemoteFile>,
    prev: Option<&FileState>,
    up_ok: bool,
    down_ok: bool,
) -> Action {
    match mode {
        SyncMode::Upload => {
            let Some(l) = local.filter(|_| up_ok) else {
                return Action::Skip;
            };
            if let (Some(p), Some(r)) = (prev, remote)
                && p.local_sha == l.sha
                && !p.remote_etag.is_empty()
                && p.remote_etag == r.etag
            {
                return Action::Unchanged;
            }
            Action::Upload
        }
        SyncMode::Download => {
            if !down_ok {
                return Action::Skip;
            }
            let Some(r) = remote else {
                return Action::Skip;
            };
            if let Some(p) = prev
                && p.remote_etag == r.etag
                && local.is_some_and(|l| l.sha == p.local_sha)
            {
                return Action::Unchanged;
            }
            Action::Download
        }
        SyncMode::Auto => {
            if !up_ok && !down_ok {
                return Action::Skip;
            }
            let Some(p) = prev else {
                // 首次见到：按允许的方向与双方存在性/时间决定
                match (local, remote) {
                    (Some(l), Some(r)) => {
                        if r.mtime > l.mtime && down_ok {
                            return Action::Download;
                        }
                        if up_ok {
                            return Action::Upload;
                        }
                        if down_ok {
                            return Action::Download;
                        }
                    }
                    (Some(_), None) if up_ok => return Action::Upload,
                    (None, Some(_)) if down_ok => return Action::Download,
                    _ => {}
                }
                return Action::Skip;
            };
            // 内容指纹或时间任一比状态表新，都算这一侧有更新（B2 下本地 mtime 可能
            // 与云端时间不同，不能只靠 mtime 比；touch 过而内容未变时按时间算新）。
            let local_changed =
                local.is_none_or(|l| l.sha != p.local_sha || l.mtime > p.local_mtime);
            let remote_changed =
                remote.is_none_or(|r| r.etag != p.remote_etag || r.mtime > p.remote_mtime);
            if !local_changed && !remote_changed {
                return Action::Unchanged;
            }
            let local_time = local.map_or(p.local_mtime, |l| l.mtime);
            let remote_time = remote.map_or(p.remote_mtime, |r| r.mtime);
            if remote_changed && (!local_changed || remote_time > local_time) && down_ok {
                return Action::Download;
            }
            if local_changed && up_ok {
                return Action::Upload;
            }
            Action::Skip
        }
    }
}

/// 扫描各同步根下的所有文件，key 为带根前缀的云端相对路径（`data/...`、`userdata/...`、`diydata/...`）。
/// 名单过滤在决策阶段按方向进行；硬排除文件直接不进入扫描结果。
pub fn collect_local(
    paths: &ConfigPaths,
    roots: &[String],
) -> Result<BTreeMap<String, LocalFile>, String> {
    let mut out = BTreeMap::new();
    for root in roots {
        let (base, prefix) = match root.as_str() {
            SYNC_ROOT_DATA => (&paths.data_dir, SYNC_ROOT_DATA),
            SYNC_ROOT_USERDATA => (&paths.userdata_dir, SYNC_ROOT_USERDATA),
            SYNC_ROOT_DIYDATA => match paths.diydata_dir.as_ref() {
                Some(base) => (base, SYNC_ROOT_DIYDATA),
                None => continue,
            },
            _ => continue,
        };
        if !base.is_dir() {
            continue;
        }
        let mut stack = vec![base.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir)
                .map_err(|e| format!("读取目录 {} 失败: {e}", dir.display()))?;
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || name.contains(".dav_tmp") {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !path.is_file() {
                    continue;
                }
                let sub = path
                    .strip_prefix(base)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let rel = format!("{prefix}/{sub}");
                if is_hard_excluded(&rel) {
                    continue;
                }
                let bytes = std::fs::read(&path)
                    .map_err(|e| format!("读取文件 {} 失败: {e}", path.display()))?;
                let mut hasher = Sha256::new();
                hasher.update(&bytes);
                let sha = hex(&hasher.finalize());
                let meta = std::fs::metadata(&path)
                    .map_err(|e| format!("读取 {} 元数据失败: {e}", path.display()))?;
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                out.insert(
                    rel,
                    LocalFile {
                        sha,
                        mtime,
                        size: bytes.len() as u64,
                    },
                );
            }
        }
    }
    Ok(out)
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// 执行一次同步，返回报告。配置缺失/凭据未填时返回错误。
pub fn run_sync(mode: SyncMode, paths: &ConfigPaths) -> Result<SyncReport, String> {
    let cfg = load_config(paths)?;
    if cfg.username.trim().is_empty() || cfg.password.is_empty() {
        return Err("未设置坚果云账号或第三方应用密码".into());
    }
    let mut state = SyncState::load(&paths.state);
    let local = collect_local(paths, &cfg.sync_roots)?;
    let agent = client::agent();
    let (remote_all, _) = client::propfind(&agent, &cfg)?;
    let remote: BTreeMap<String, RemoteFile> = remote_all
        .into_iter()
        .filter(|(rel, _)| {
            cfg.sync_roots
                .iter()
                .any(|r| rel.starts_with(&format!("{r}/")))
        })
        .collect();
    let mut report = SyncReport::default();

    // 决定每个相对路径的动作；下载方向用下载名单，上传方向用上传名单。
    let mut keys: Vec<&String> = local.keys().chain(remote.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut actions: Vec<(String, Action)> = Vec::new();
    for rel in keys {
        if is_hard_excluded(rel) || root_for_rel(paths, rel).is_none() {
            continue;
        }
        let up_ok = allowed(&cfg.upload_allow, &cfg.upload_deny, rel);
        let down_ok = allowed(&cfg.download_allow, &cfg.download_deny, rel);
        let act = decide(
            mode,
            local.get(rel),
            remote.get(rel),
            state.files.get(rel),
            up_ok,
            down_ok,
        );
        actions.push((rel.clone(), act));
    }

    let uploads: Vec<String> = actions
        .iter()
        .filter(|(_, a)| *a == Action::Upload)
        .map(|(r, _)| r.clone())
        .collect();
    if !uploads.is_empty() {
        client::ensure_remote_dirs(&agent, &cfg, &uploads)?;
    }

    for (rel, act) in actions {
        match act {
            Action::Unchanged => {
                report.unchanged += 1;
                align_state(&mut state, &local, &remote, &rel);
            }
            Action::Skip => report.skipped += 1,
            Action::Upload => match upload_one(&agent, &cfg, paths, &rel) {
                Ok(fs) => {
                    report.uploaded += 1;
                    state.files.insert(rel, fs);
                }
                Err(e) => report.errors.push(e),
            },
            Action::Download => match download_one(&agent, &cfg, paths, &rel, &remote[&rel]) {
                Ok(fs) => {
                    report.downloaded += 1;
                    state.files.insert(rel, fs);
                }
                Err(e) => report.errors.push(e),
            },
        }
    }

    state.save(&paths.state)?;
    Ok(report)
}

/// 内容无差异时对齐状态表时间，不动任何文件内容与 mtime。
fn align_state(
    state: &mut SyncState,
    local: &BTreeMap<String, LocalFile>,
    remote: &BTreeMap<String, RemoteFile>,
    rel: &str,
) {
    let l = local.get(rel);
    let r = remote.get(rel);
    let entry = state.files.entry(rel.to_string()).or_default();
    if let Some(l) = l {
        entry.local_sha = l.sha.clone();
        entry.local_mtime = l.mtime;
    }
    if let Some(r) = r {
        entry.remote_etag = r.etag.clone();
        entry.remote_mtime = r.mtime;
        entry.remote_size = r.size;
    }
}

fn upload_one(
    agent: &ureq::Agent,
    cfg: &WebdavConfig,
    paths: &ConfigPaths,
    rel: &str,
) -> Result<FileState, String> {
    let (base, sub) = root_for_rel(paths, rel).ok_or_else(|| format!("未知同步根: {rel}"))?;
    let full = resolve_under(base, sub)?;
    let bytes = std::fs::read(&full).map_err(|e| format!("读取 {} 失败: {e}", full.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha = hex(&hasher.finalize());
    let meta =
        std::fs::metadata(&full).map_err(|e| format!("读取 {} 元数据失败: {e}", full.display()))?;
    let local_mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    client::put(agent, cfg, rel, &bytes)?;
    let r = client::propfind_one(agent, cfg, rel).unwrap_or_default();
    // B2：上传后本地 mtime 不动，保留定稿时间。
    Ok(FileState {
        local_sha: sha,
        local_mtime,
        remote_etag: r.etag,
        remote_mtime: r.mtime,
        remote_size: r.size,
    })
}

fn download_one(
    agent: &ureq::Agent,
    cfg: &WebdavConfig,
    paths: &ConfigPaths,
    rel: &str,
    remote: &RemoteFile,
) -> Result<FileState, String> {
    let (base, sub) = root_for_rel(paths, rel).ok_or_else(|| format!("未知同步根: {rel}"))?;
    let full = resolve_under(base, sub)?;
    let bytes = client::get(agent, cfg, rel)?;
    if remote.size > 0 && bytes.len() as u64 != remote.size {
        return Err(format!(
            "下载 {rel} 长度不符：{} != {}",
            bytes.len(),
            remote.size
        ));
    }
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建 {} 失败: {e}", parent.display()))?;
    }
    let tmp = tmp_path(&full);
    std::fs::write(&tmp, &bytes)
        .map_err(|e| format!("写入临时文件 {} 失败: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &full).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换 {} 失败: {e}", full.display())
    })?;
    // B2：下载后把本地 mtime 设为云端 getlastmodified。
    if remote.mtime > 0 {
        let t = UNIX_EPOCH + Duration::from_secs(remote.mtime as u64);
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&full) {
            let _ = file.set_modified(t);
        }
    }
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha = hex(&hasher.finalize());
    let local_mtime = remote.mtime;
    Ok(FileState {
        local_sha: sha,
        local_mtime,
        remote_etag: remote.etag.clone(),
        remote_mtime: remote.mtime,
        remote_size: bytes.len() as u64,
    })
}

fn tmp_path(full: &Path) -> PathBuf {
    let name = full
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    full.with_file_name(format!(".{name}.dav_tmp"))
}

/// 防止配置里的相对路径逃逸出对应同步根目录。
fn resolve_under(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for seg in rel.split('/').filter(|s| !s.is_empty()) {
        if seg == "." || seg == ".." || seg.contains('\\') {
            return Err(format!("非法相对路径: {rel}"));
        }
        out.push(seg);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lf(sha: &str, mtime: i64) -> LocalFile {
        LocalFile {
            sha: sha.into(),
            mtime,
            size: 10,
        }
    }
    fn rf(etag: &str, mtime: i64) -> RemoteFile {
        RemoteFile {
            etag: etag.into(),
            mtime,
            size: 10,
        }
    }
    fn fs(local_sha: &str, local_mtime: i64, etag: &str, remote_mtime: i64) -> FileState {
        FileState {
            local_sha: local_sha.into(),
            local_mtime,
            remote_etag: etag.into(),
            remote_mtime,
            remote_size: 10,
        }
    }

    #[test]
    fn manual_upload_ignores_time() {
        let local = lf("sha2", 100);
        let remote = rf("etag1", 999);
        let prev = fs("sha1", 100, "etag1", 999);
        assert_eq!(
            decide(
                SyncMode::Upload,
                Some(&local),
                Some(&remote),
                Some(&prev),
                true,
                true
            ),
            Action::Upload
        );
        let same = lf("sha1", 100);
        assert_eq!(
            decide(
                SyncMode::Upload,
                Some(&same),
                Some(&remote),
                Some(&prev),
                true,
                true
            ),
            Action::Unchanged
        );
    }

    #[test]
    fn manual_download_ignores_time() {
        let local = lf("sha1", 999);
        let remote = rf("etag2", 100);
        let prev = fs("sha1", 999, "etag1", 100);
        assert_eq!(
            decide(
                SyncMode::Download,
                Some(&local),
                Some(&remote),
                Some(&prev),
                true,
                true
            ),
            Action::Download
        );
    }

    #[test]
    fn auto_picks_newer_side() {
        let prev = fs("sha1", 1000, "etag1", 1000);
        let local = lf("sha1", 2000);
        let remote = rf("etag1", 1000);
        assert_eq!(
            decide(
                SyncMode::Auto,
                Some(&local),
                Some(&remote),
                Some(&prev),
                true,
                true
            ),
            Action::Upload
        );
        let local2 = lf("sha1", 1000);
        let remote2 = rf("etag2", 2000);
        assert_eq!(
            decide(
                SyncMode::Auto,
                Some(&local2),
                Some(&remote2),
                Some(&prev),
                true,
                true
            ),
            Action::Download
        );
    }

    #[test]
    fn respects_direction_lists() {
        let local = lf("sha2", 2000);
        let remote = rf("etag1", 1000);
        assert_eq!(
            decide(
                SyncMode::Upload,
                Some(&local),
                Some(&remote),
                None,
                false,
                true
            ),
            Action::Skip
        );
        assert_eq!(
            decide(
                SyncMode::Download,
                Some(&local),
                Some(&remote),
                None,
                true,
                false
            ),
            Action::Skip
        );
    }

    #[test]
    fn rejects_path_escape() {
        assert!(resolve_under(Path::new("data"), "../evil").is_err());
        assert!(
            resolve_under(Path::new("data"), "a/b")
                .unwrap()
                .ends_with("a/b")
        );
    }
}
