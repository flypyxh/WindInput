//! WebDAV 同步的路径与配置读取：统一走 core 的四层配置（`[webdav_sync]`）。

use std::path::PathBuf;

use wind_config::{Config, webdav_sync::WebdavSyncConfig};

pub use wind_config::webdav_sync::{
    DEFAULT_CLOUD_DIR, DEFAULT_INTERVAL_MINUTES, DEFAULT_SERVER_URL, SYNC_ROOT_DATA,
    SYNC_ROOT_USERDATA, is_hard_excluded, normalize_cloud_dir, normalize_sync_roots,
    parse_set_value,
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
        Ok(Self {
            data_dir,
            userdata_dir,
            state: user_dir.join(STATE_FILE),
        })
    }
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
