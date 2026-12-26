//! WebDAV 数据源同步配置（`[webdav_sync]`，走 core 四层配置体系）。
//!
//! 与输入方案无关：这是安装目录下 `data/` 整目录级的同步行为，故落在系统配置域，
//! 而不塞进 `*.schema.toml`。凭据同样在此段内，`config` 导出/分享时需留意。

use serde::{Deserialize, Serialize};

pub const DEFAULT_SERVER_URL: &str = "https://dav.jianguoyun.com/dav/";
pub const DEFAULT_CLOUD_DIR: &str = "FlyPY-Data";
pub const DEFAULT_INTERVAL_MINUTES: i64 = 30;
pub const SYNC_ROOT_DATA: &str = "data";
pub const SYNC_ROOT_USERDATA: &str = "userdata";
pub const SYNC_ROOT_DIYDATA: &str = "diydata";

/// 自定义目录预设：Windows 为 D:\\IME\\userfiles，其它平台留空由用户自填 POSIX 绝对路径。
#[cfg(windows)]
pub const DEFAULT_DIYDATA_DIR: &str = "D:\\IME\\userfiles";
#[cfg(not(windows))]
pub const DEFAULT_DIYDATA_DIR: &str = "";

/// 归一化同步根列表：只认 `data` / `userdata` / `diydata`，去重并稳定排序；空则回落 `["data"]`。
pub fn normalize_sync_roots(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        let v = item.trim().trim_matches('/').to_ascii_lowercase();
        if (v == SYNC_ROOT_DATA || v == SYNC_ROOT_USERDATA || v == SYNC_ROOT_DIYDATA)
            && !out.contains(&v)
        {
            out.push(v);
        }
    }
    if out.is_empty() {
        out.push(SYNC_ROOT_DATA.to_string());
    }
    out.sort_by_key(|v| match v.as_str() {
        SYNC_ROOT_DATA => 0,
        SYNC_ROOT_USERDATA => 1,
        _ => 2,
    });
    out
}

#[cfg(windows)]
fn is_valid_absolute_dir(v: &str) -> bool {
    let bytes = v.as_bytes();
    !v.starts_with("\\\\")
        && bytes.len() >= 4
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && !bytes[3..].contains(&b':')
        && std::path::Path::new(v).is_absolute()
}

#[cfg(not(windows))]
fn is_valid_absolute_dir(v: &str) -> bool {
    v.starts_with('/') && v.len() >= 2 && std::path::Path::new(v).is_absolute()
}

/// 归一化自定义绝对目录 `diydata_dir`：按当前平台只接受绝对路径，禁止根目录、UNC 与 `..`。
/// 语义边界（不得与安装目录重叠等）由 `wind-webdav-sync::config` 再校验。
pub fn normalize_diydata_dir(raw: &str) -> Result<String, String> {
    let v = raw.trim().trim_matches('"').trim();
    let v = v.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR);
    let v = v.trim_end_matches(std::path::MAIN_SEPARATOR_STR);
    if !is_valid_absolute_dir(v)
        || v.chars().any(char::is_control)
        || std::path::Path::new(v)
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("diydata_dir 须为当前平台的绝对路径（不能是根目录、UNC 或含 ..）".into());
    }
    Ok(v.to_string())
}

/// 硬排除：无论黑白名单如何配置，这两个文件都不参与同步。
/// `userdata/config.toml` 含坚果云账号密码；`webdav_sync_state.json` 是差异判定依据本身。
pub fn is_hard_excluded(rel: &str) -> bool {
    let r = rel
        .trim()
        .trim_start_matches('/')
        .replace('\\', "/")
        .to_ascii_lowercase();
    matches!(
        r.as_str(),
        "userdata/config.toml" | "userdata/webdav_sync_state.json"
    )
}

/// WebDAV 同步配置。四组名单均相对云端 `cloud_dir`（根前缀 `data/`、`userdata/` 或 `diydata/`），
/// 支持 `*`、`?`、`**`，黑名单优先；`sync_roots` 选择参与同步的本地目录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebdavSyncConfig {
    /// WebDAV 服务器地址（以 `/` 结尾）。
    pub server_url: String,
    /// 账号（坚果云注册邮箱）。
    pub username: String,
    /// 第三方应用密码；可为空，空则同步报「未设置凭据」。
    pub password: String,
    /// 云端同步文件夹名，相对 `server_url`。
    pub cloud_dir: String,
    /// 参与同步的本地目录（`data` / `userdata` / `diydata`），默认仅 `["data"]`。
    pub sync_roots: Vec<String>,
    /// `diydata` 对应的本地绝对路径；为空表示未启用自定义目录。
    pub diydata_dir: String,
    /// 定时自动同步总开关；手动上传/下载始终可用。
    pub auto_enabled: bool,
    /// 定时自动同步间隔（分钟），1–1440。
    pub interval_minutes: i64,
    /// 上传白名单；空 = 上传方向全部允许。
    pub upload_allow: Vec<String>,
    /// 上传黑名单；优先于上传白名单。
    pub upload_deny: Vec<String>,
    /// 下载白名单；空 = 下载方向全部允许。
    pub download_allow: Vec<String>,
    /// 下载黑名单；优先于下载白名单。
    pub download_deny: Vec<String>,
}

impl Default for WebdavSyncConfig {
    fn default() -> Self {
        Self {
            server_url: DEFAULT_SERVER_URL.to_string(),
            username: String::new(),
            password: String::new(),
            cloud_dir: DEFAULT_CLOUD_DIR.to_string(),
            sync_roots: vec![SYNC_ROOT_DATA.to_string()],
            diydata_dir: DEFAULT_DIYDATA_DIR.to_string(),
            auto_enabled: false,
            interval_minutes: DEFAULT_INTERVAL_MINUTES,
            upload_allow: Vec::new(),
            upload_deny: Vec::new(),
            download_allow: Vec::new(),
            download_deny: Vec::new(),
        }
    }
}

/// 云端目录名归一化：去首尾斜杠/空白，禁止 `..`、反斜杠与控制字符。
pub fn normalize_cloud_dir(raw: &str) -> Result<String, String> {
    let v = raw.trim().trim_matches('/').trim_matches('\\').trim();
    if v.is_empty() {
        return Err("cloud_dir 不能为空".into());
    }
    if v.contains("..") || v.contains('\\') || v.chars().any(char::is_control) {
        return Err("cloud_dir 含非法字符".into());
    }
    Ok(v.to_string())
}

/// 把直通命令 `webdav set` 的裸键与原始字符串转成 `config.set_user_value` 所需的路径与 TOML 值。
///
/// 校验与归一化集中在此，CLI 与设置界面共用，避免两边各写一份解析导致漂移。
/// 传空字符串即清空该键（写空串或空数组，经 `set_user_value` 剪枝回到默认）。
pub fn parse_set_value(key: &str, raw: &str) -> Result<toml::Value, String> {
    let value = raw.trim();
    match key {
        "server_url" => {
            let v = value.trim_end_matches('/');
            if !v.starts_with("http://") && !v.starts_with("https://") {
                return Err("server_url 须以 http:// 或 https:// 开头".into());
            }
            Ok(toml::Value::String(format!("{v}/")))
        }
        "username" | "password" => Ok(toml::Value::String(value.to_string())),
        "cloud_dir" => Ok(toml::Value::String(normalize_cloud_dir(value)?)),
        "sync_roots" => Ok(toml::Value::Array(parse_roots(value)?)),
        "diydata_dir" => Ok(toml::Value::String(normalize_diydata_dir(value)?)),
        "auto_enabled" => Ok(toml::Value::Boolean(parse_bool(value)?)),
        "interval_minutes" => {
            let n: i64 = value
                .parse()
                .map_err(|_| format!("interval_minutes 须为 1–1440 的整数: {value}"))?;
            if !(1..=1440).contains(&n) {
                return Err("interval_minutes 须在 1–1440 分钟之间".into());
            }
            Ok(toml::Value::Integer(n))
        }
        "upload_allow" | "upload_deny" | "download_allow" | "download_deny" => {
            Ok(toml::Value::Array(parse_list(value)))
        }
        _ => Err(format!("未知配置项: {key}")),
    }
}

fn parse_roots(v: &str) -> Result<Vec<toml::Value>, String> {
    let mut out: Vec<String> = Vec::new();
    for item in v.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        let s = item.trim_matches('/').to_ascii_lowercase();
        if s != SYNC_ROOT_DATA && s != SYNC_ROOT_USERDATA && s != SYNC_ROOT_DIYDATA {
            return Err(format!("sync_roots 只认 data、userdata、diydata: {item}"));
        }
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out.into_iter().map(toml::Value::String).collect())
}

fn parse_bool(v: &str) -> Result<bool, String> {
    match v.to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(format!("布尔值只认 on/off/true/false/1/0: {v}")),
    }
}

fn parse_list(v: &str) -> Vec<toml::Value> {
    v.split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| toml::Value::String(s.replace('\\', "/")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_set_value_covers_all_keys() {
        assert_eq!(
            parse_set_value("server_url", "https://dav.jianguoyun.com/dav").unwrap(),
            toml::Value::String("https://dav.jianguoyun.com/dav/".into())
        );
        assert_eq!(
            parse_set_value("cloud_dir", "/FlyPY-Data/").unwrap(),
            toml::Value::String("FlyPY-Data".into())
        );
        assert_eq!(
            parse_set_value("sync_roots", "userdata,data,data").unwrap(),
            toml::Value::Array(vec![
                toml::Value::String("userdata".into()),
                toml::Value::String("data".into()),
            ])
        );
        assert_eq!(
            parse_set_value("sync_roots", "diydata,data,userdata").unwrap(),
            toml::Value::Array(vec![
                toml::Value::String("diydata".into()),
                toml::Value::String("data".into()),
                toml::Value::String("userdata".into()),
            ])
        );
        assert!(normalize_diydata_dir("relative/dir").is_err());
        assert_eq!(
            parse_set_value("sync_roots", "").unwrap(),
            toml::Value::Array(vec![])
        );
        assert_eq!(
            normalize_sync_roots(&["userdata".into(), "data".into(), "evil".into()]),
            vec!["data".to_string(), "userdata".to_string()]
        );
        assert!(is_hard_excluded("userdata/config.toml"));
        assert!(is_hard_excluded("userdata/webdav_sync_state.json"));
        assert!(!is_hard_excluded("userdata/data/flypy/user.dict.yaml"));
        assert_eq!(
            parse_set_value("auto_enabled", "on").unwrap(),
            toml::Value::Boolean(true)
        );
        assert_eq!(
            parse_set_value("interval_minutes", "15").unwrap(),
            toml::Value::Integer(15)
        );
        assert_eq!(
            parse_set_value("upload_allow", "schemas/**,config.toml; *.wdat").unwrap(),
            toml::Value::Array(vec![
                toml::Value::String("schemas/**".into()),
                toml::Value::String("config.toml".into()),
                toml::Value::String("*.wdat".into()),
            ])
        );
        assert_eq!(
            parse_set_value("password", "").unwrap(),
            toml::Value::String(String::new())
        );
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(parse_set_value("cloud_dir", "../evil").is_err());
        assert!(parse_set_value("interval_minutes", "0").is_err());
        assert!(parse_set_value("interval_minutes", "1441").is_err());
        assert!(parse_set_value("auto_enabled", "maybe").is_err());
        assert!(parse_set_value("server_url", "dav.jianguoyun.com").is_err());
        assert!(parse_set_value("sync_roots", "evil").is_err());
        assert!(parse_set_value("diydata_dir", "relative/dir").is_err());
        assert!(parse_set_value("unknown", "x").is_err());
    }
}

#[cfg(windows)]
#[test]
fn diydata_dir_windows_paths() {
    assert_eq!(normalize_diydata_dir(" D:/MyData/ ").unwrap(), "D:\\MyData");
    assert_eq!(
        parse_set_value("diydata_dir", "E:\\Notes").unwrap(),
        toml::Value::String("E:\\Notes".into())
    );
    assert_eq!(DEFAULT_DIYDATA_DIR, "D:\\IME\\userfiles");
    assert!(parse_set_value("diydata_dir", "D:\\").is_err());
    assert!(parse_set_value("diydata_dir", "\\\\server\\share\\dir").is_err());
}

#[cfg(not(windows))]
#[test]
fn diydata_dir_unix_paths() {
    assert_eq!(
        normalize_diydata_dir(" /tmp/mydata/ ").unwrap(),
        "/tmp/mydata"
    );
    assert_eq!(
        parse_set_value("diydata_dir", "/home/u/notes").unwrap(),
        toml::Value::String("/home/u/notes".into())
    );
    assert_eq!(DEFAULT_DIYDATA_DIR, "");
    assert!(parse_set_value("diydata_dir", "/").is_err());
    assert!(parse_set_value("diydata_dir", "/tmp/../etc").is_err());
}
