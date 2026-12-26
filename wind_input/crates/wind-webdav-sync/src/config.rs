//! WebDAV 同步的路径与配置读取：统一走 core 的四层配置（`[webdav_sync]`）。

use std::path::{Path, PathBuf};

use wind_config::{Config, webdav_sync::WebdavSyncConfig};

pub use wind_config::webdav_sync::{
    DEFAULT_CLOUD_DIR, DEFAULT_INTERVAL_MINUTES, DEFAULT_SERVER_URL, SYNC_ROOT_DATA,
    SYNC_ROOT_DIYDATA, SYNC_ROOT_USERDATA, is_hard_excluded, normalize_cloud_dir,
    normalize_sync_roots, parse_set_value,
};

/// 本 crate 消费的配置形态；与 core 的 `[webdav_sync]` 段是同一类型。
pub type WebdavConfig = WebdavSyncConfig;

/// 状态表文件名（不是配置键，独立于 `config.toml`）。
pub const STATE_FILE: &str = "webdav_sync_state.json";

#[derive(Debug, Clone)]
pub struct ConfigPaths {
    /// `data` 根目录：安装目录下的 `data`。
    pub data_dir: PathBuf,
    /// `userdata` 根目录：与 `data` 并列，用户主题/用户词库等。
    pub userdata_dir: PathBuf,
    /// `diydata` 根目录：用户配置的单个本地绝对路径；空/非法/与安装目录重叠时为 None。
    pub diydata_dir: Option<PathBuf>,
    /// 状态表：与 core 用户配置同目录（便携版 `<安装根>/localdata`，安装版 `%APPDATA%\<app>`）。
    pub state: PathBuf,
}

impl ConfigPaths {
    pub fn resolve() -> Result<Self, String> {
        let data_dir =
            Config::data_dir().ok_or_else(|| "无法确定安装目录（data/ 位置未知）".to_string())?;
        let user_dir =
            Config::user_config_dir().ok_or_else(|| "无法确定用户配置目录".to_string())?;
        let userdata_dir = data_dir
            .parent()
            .map(|p| p.join(SYNC_ROOT_USERDATA))
            .unwrap_or_else(|| user_dir.clone());
        let diydata_dir = Config::load(Some(&data_dir))
            .ok()
            .and_then(|cfg| resolve_diydata_dir(&cfg.webdav_sync.diydata_dir, &data_dir));
        Ok(Self {
            data_dir,
            userdata_dir,
            diydata_dir,
            state: user_dir.join(STATE_FILE),
        })
    }
}

/// 解析 `diydata_dir` 并排除与安装目录重叠的路径（含安装目录自身、其父目录或其子目录），
/// 避免双向同步把安装目录/状态表卷进去形成递归；目录可暂不存在，等待用户创建或下载时生成。
fn resolve_diydata_dir(raw: &str, data_dir: &Path) -> Option<PathBuf> {
    if raw.trim().is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return None;
    }
    let app_root = data_dir.parent()?;
    if path.starts_with(app_root) || app_root.starts_with(&path) {
        return None;
    }
    Some(path)
}

/// 读取 core 四层合并后的 `[webdav_sync]` 配置，并归一化 `sync_roots`。
pub fn load_config(paths: &ConfigPaths) -> Result<WebdavConfig, String> {
    let cfg =
        Config::load(Some(&paths.data_dir)).map_err(|e| format!("读取 core 配置失败: {e}"))?;
    let mut ws = cfg.webdav_sync;
    ws.sync_roots = normalize_sync_roots(&ws.sync_roots);
    Ok(ws)
}

/// 按云端相对路径的首段（同步根）返回对应的本地根目录。
pub fn root_for_rel<'a>(paths: &'a ConfigPaths, rel: &'a str) -> Option<(&'a PathBuf, &'a str)> {
    let (root_name, rest) = rel.split_once('/')?;
    match root_name {
        SYNC_ROOT_DATA => Some((&paths.data_dir, rest)),
        SYNC_ROOT_USERDATA => Some((&paths.userdata_dir, rest)),
        SYNC_ROOT_DIYDATA => paths.diydata_dir.as_ref().map(|base| (base, rest)),
        _ => None,
    }
}

/// 把一个直通 `webdav set` 的键值写进 core 用户层配置，立即落盘并热生效。
///
/// `key` 为 `[webdav_sync]` 下的裸键名；`raw` 为空即清空该键（回到出厂/默认）。
pub fn set_user_config(key: &str, raw: &str) -> Result<(), String> {
    let value = parse_set_value(key, raw)?;
    Config::set_user_value(&["webdav_sync", key], value)
        .map_err(|e| format!("写入 webdav_sync.{key} 失败: {e}"))
}
