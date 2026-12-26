//! 同步状态表：记录每个文件的本地/云端指纹与时间，供差异判定与自动同步使用。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncState {
    #[serde(default)]
    pub files: BTreeMap<String, FileState>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileState {
    /// 本地内容 SHA-256（十六进制小写）。
    pub local_sha: String,
    /// 本地文件修改时间（Unix 秒，UTC）；上传后保留原值（B2）。
    pub local_mtime: i64,
    /// 云端 ETag（坚果云内容指纹，非标准哈希，仅作云端侧对比）。
    pub remote_etag: String,
    /// 云端 getlastmodified 解析出的 Unix 秒（UTC）。
    pub remote_mtime: i64,
    pub remote_size: u64,
}

impl SyncState {
    pub fn load(path: &Path) -> Self {
        if !path.is_file() {
            return Self::default();
        }
        let mut st: Self = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => return Self::default(),
        };
        // 兼容并排目录之前的旧状态表：旧 key 相对 data/，补上 `data/` 前缀，
        // 避免云端目录结构变更后把所有文件当成新文件重新传一遍。
        let old: Vec<(String, FileState)> = st
            .files
            .iter()
            .filter(|(k, _)| !k.starts_with("data/") && !k.starts_with("userdata/"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in old {
            st.files.remove(&k);
            st.files.insert(format!("data/{k}"), v);
        }
        st
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text =
            serde_json::to_string_pretty(self).map_err(|e| format!("序列化状态表失败: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建 {} 失败: {e}", parent.display()))?;
        }
        let tmp = path.with_extension("json.dav_tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("写入 {} 失败: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("替换 {} 失败: {e}", path.display())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_keys_to_data_prefix() {
        let dir =
            std::env::temp_dir().join(format!("wind_webdav_state_mig_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("state.json");
        std::fs::write(
            &p,
            r#"{"files":{"schemas/flypy/00_xh.wdat":{"local_sha":"abcd","local_mtime":1,"remote_etag":"e1","remote_mtime":2,"remote_size":42}}}"#,
        )
        .unwrap();
        let got = SyncState::load(&p);
        assert!(got.files.contains_key("data/schemas/flypy/00_xh.wdat"));
        assert!(!got.files.contains_key("schemas/flypy/00_xh.wdat"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_missing_and_roundtrip() {
        let dir = std::env::temp_dir().join(format!("wind_webdav_state_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("state.json");
        assert!(SyncState::load(&p).files.is_empty());
        let mut st = SyncState::default();
        st.files.insert(
            "data/schemas/flypy/00_xh.wdat".into(),
            FileState {
                local_sha: "abcd".into(),
                local_mtime: 1_700_000_000,
                remote_etag: "etag1".into(),
                remote_mtime: 1_700_000_100,
                remote_size: 42,
            },
        );
        st.save(&p).unwrap();
        let got = SyncState::load(&p);
        assert_eq!(got.files.len(), 1);
        assert_eq!(
            got.files["data/schemas/flypy/00_xh.wdat"].remote_etag,
            "etag1"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
