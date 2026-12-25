//! 轻量 WebDAV 客户端：只用 ureq 发 PROPFIND / MKCOL / PUT / GET，响应 XML 手写解析，不引额外依赖。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use base64::Engine;
use chrono::DateTime;
use percent_encoding::percent_decode_str;
use url::Url;

use crate::config::WebdavConfig;

#[derive(Debug, Clone, Default)]
pub struct RemoteFile {
    pub etag: String,
    /// getlastmodified 解析出的 Unix 秒（UTC）。
    pub mtime: i64,
    pub size: u64,
}

/// 单次 PROPFIND 的解析结果：(文件, 子目录, 目录是否存在)。
pub type DirListing = (BTreeMap<String, RemoteFile>, Vec<String>, bool);

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(120))
        .timeout_write(std::time::Duration::from_secs(120))
        .build()
}

fn auth(cfg: &WebdavConfig) -> String {
    let raw = format!("{}:{}", cfg.username, cfg.password);
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(raw.as_bytes())
    )
}

fn base_url(cfg: &WebdavConfig) -> Result<Url, String> {
    let mut url = Url::parse(&cfg.server_url).map_err(|e| format!("server_url 非法: {e}"))?;
    url.path_segments_mut()
        .map_err(|_| "server_url 不能作为 base".to_string())?
        .pop_if_empty();
    Ok(url)
}

fn file_url(cfg: &WebdavConfig, rel: &str) -> Result<String, String> {
    let mut url = base_url(cfg)?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| "server_url 不能作为 base".to_string())?;
        segs.push(&cfg.cloud_dir);
        for seg in rel.split('/').filter(|s| !s.is_empty()) {
            segs.push(seg);
        }
    }
    Ok(url.to_string())
}

fn mkcol(agent: &ureq::Agent, cfg: &WebdavConfig, rel: &str) -> Result<(), String> {
    let url = file_url(cfg, rel)?;
    match agent
        .request("MKCOL", &url)
        .set("Authorization", &auth(cfg))
        .call()
    {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(code, _)) if code == 405 || code == 409 => Ok(()),
        Err(e) => Err(format!("创建云端目录 {} 失败: {e}", url)),
    }
}

/// 确保云端根目录及本次涉及的所有父目录存在（去重，已存在视为成功）。
pub fn ensure_remote_dirs(
    agent: &ureq::Agent,
    cfg: &WebdavConfig,
    rels: &[String],
) -> Result<(), String> {
    let mut dirs = BTreeSet::new();
    for rel in rels {
        let clean = rel.trim_matches('/');
        if let Some((parent, _)) = clean.rsplit_once('/') {
            let mut acc = String::new();
            for seg in parent.split('/').filter(|s| !s.is_empty()) {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(seg);
                dirs.insert(acc.clone());
            }
        }
    }
    mkcol(agent, cfg, "")?;
    for dir in dirs {
        mkcol(agent, cfg, &dir)?;
    }
    Ok(())
}

/// 列出云端目录内所有层级的文件（相对 `cloud_dir` 的路径 → RemoteFile）。
/// 用 `Depth: 1` 逐层递归，不依赖服务器支持 `Depth: infinity`。
/// 目录不存在时返回空表与 `false`。
pub fn propfind(
    agent: &ureq::Agent,
    cfg: &WebdavConfig,
) -> Result<(BTreeMap<String, RemoteFile>, bool), String> {
    let (mut files, dirs, exists) = list_dir(agent, cfg, "")?;
    if !exists {
        return Ok((BTreeMap::new(), false));
    }
    let mut queue = dirs;
    let mut seen = BTreeSet::new();
    while let Some(dir) = queue.pop() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let (sub_files, sub_dirs, _) = list_dir(agent, cfg, &dir)?;
        files.extend(sub_files);
        queue.extend(sub_dirs);
    }
    Ok((files, true))
}

/// 对单个目录发 `Depth: 1` PROPFIND，返回 `(文件, 子目录, 目录是否存在)`。
fn list_dir(agent: &ureq::Agent, cfg: &WebdavConfig, rel: &str) -> Result<DirListing, String> {
    let url = file_url(cfg, rel)?;
    let resp = match agent
        .request("PROPFIND", &url)
        .set("Depth", "1")
        .set("Authorization", &auth(cfg))
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => {
            return Ok((BTreeMap::new(), Vec::new(), false));
        }
        Err(e) => return Err(format!("列云端目录 {rel} 失败: {e}")),
    };
    let body = resp
        .into_string()
        .map_err(|e| format!("读取 PROPFIND 响应失败: {e}"))?;
    let prefix = base_url(cfg)?.path().trim_end_matches('/').to_string();
    let root_prefix = format!("{}/{}", prefix, cfg.cloud_dir);
    Ok(parse_propfind(&body, &root_prefix))
}

/// 只取单个文件的 ETag 与 getlastmodified（PUT 后刷新状态用）。
pub fn propfind_one(
    agent: &ureq::Agent,
    cfg: &WebdavConfig,
    rel: &str,
) -> Result<RemoteFile, String> {
    let url = file_url(cfg, rel)?;
    let resp = agent
        .request("PROPFIND", &url)
        .set("Depth", "0")
        .set("Authorization", &auth(cfg))
        .call()
        .map_err(|e| format!("查询云端文件 {rel} 失败: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("读取 PROPFIND 响应失败: {e}"))?;
    let (files, _, _) = parse_propfind(&body, "");
    files
        .into_values()
        .next()
        .ok_or_else(|| format!("云端文件 {rel} 无属性返回"))
}

pub fn put(agent: &ureq::Agent, cfg: &WebdavConfig, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let url = file_url(cfg, rel)?;
    let resp = agent
        .put(&url)
        .set("Authorization", &auth(cfg))
        .send_bytes(bytes)
        .map_err(|e| format!("上传 {rel} 失败: {e}"))?;
    if (200..300).contains(&resp.status()) {
        Ok(())
    } else {
        Err(format!("上传 {rel} 返回 HTTP {}", resp.status()))
    }
}

pub fn get(agent: &ureq::Agent, cfg: &WebdavConfig, rel: &str) -> Result<Vec<u8>, String> {
    let url = file_url(cfg, rel)?;
    let resp = agent
        .get(&url)
        .set("Authorization", &auth(cfg))
        .call()
        .map_err(|e| format!("下载 {rel} 失败: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取 {rel} 失败: {e}"))?;
    Ok(buf)
}

/// 从 PROPFIND 207 XML 中抽取文件与子目录条目；相对路径均相对 `root_prefix`。
fn parse_propfind(xml: &str, root_prefix: &str) -> DirListing {
    let mut files = BTreeMap::new();
    let mut dirs = Vec::new();
    let mut exists = false;
    for chunk in xml.split("<d:response>").skip(1) {
        let chunk = chunk.split("</d:response>").next().unwrap_or("");
        exists = true;
        let href = tag_text(chunk, "href").unwrap_or_default();
        let href = percent_decode_str(&href).decode_utf8_lossy().to_string();
        let rel = if root_prefix.is_empty() {
            href.trim_start_matches('/').to_string()
        } else {
            match href.strip_prefix(root_prefix) {
                Some(rest) => rest.trim_start_matches('/').to_string(),
                None => continue,
            }
        };
        let rel = rel.trim_end_matches('/').to_string();
        if rel.is_empty() {
            continue;
        }
        if is_collection(chunk) {
            dirs.push(rel);
            continue;
        }
        let etag = tag_text(chunk, "getetag").unwrap_or_default();
        let mtime = tag_text(chunk, "getlastmodified")
            .and_then(|s| DateTime::parse_from_rfc2822(&s).ok())
            .map(|dt| dt.timestamp())
            .unwrap_or(0);
        let size = tag_text(chunk, "getcontentlength")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        files.insert(rel, RemoteFile { etag, mtime, size });
    }
    (files, dirs, exists)
}

/// 判定 `<d:resourcetype>` 内是否含 `collection`，避免文件名带该字样被误判成目录。
fn is_collection(chunk: &str) -> bool {
    let Some(pos) = chunk.find("resourcetype") else {
        return false;
    };
    let Some(after_open) = chunk[pos..].find('>').map(|i| &chunk[pos + i + 1..]) else {
        return false;
    };
    let end = after_open.find("</").unwrap_or(after_open.len());
    after_open[..end]
        .to_ascii_lowercase()
        .contains("collection")
}

/// 取 XML 标签文本（忽略命名空间前缀与属性）。
fn tag_text(chunk: &str, local_name: &str) -> Option<String> {
    let mut rest = chunk;
    while let Some(pos) = rest.find('<') {
        rest = &rest[pos + 1..];
        let end = rest.find('>')?;
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let name = tag
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or(name);
        if local != local_name {
            continue;
        }
        if tag.starts_with('/') || tag.ends_with("/>") {
            return Some(String::new());
        }
        let close_tag = format!("</{name}>");
        let value_end = rest.find(&close_tag)?;
        return Some(rest[..value_end].trim().to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">
      <d:response><d:href>/dav/FlyPY-Data/</d:href><d:propstat><d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
      </d:prop></d:propstat></d:response>
      <d:response><d:href>/dav/FlyPY-Data/schemas/</d:href><d:propstat><d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
      </d:prop></d:propstat></d:response>
      <d:response><d:href>/dav/FlyPY-Data/schemas/flypy/00_xh.wdat</d:href><d:propstat><d:prop>
        <d:getetag>abc123</d:getetag><d:getcontentlength>4314233</d:getcontentlength>
        <d:getlastmodified>Tue, 01 Dec 2026 02:00:00 GMT</d:getlastmodified>
      </d:prop></d:propstat></d:response>
    </d:multistatus>"#;

    #[test]
    fn parses_propfind_and_http_date() {
        let (files, dirs, exists) = parse_propfind(SAMPLE, "/dav/FlyPY-Data");
        assert!(exists);
        assert_eq!(dirs, ["schemas"]);
        assert_eq!(files.len(), 1);
        let f = &files["schemas/flypy/00_xh.wdat"];
        assert_eq!(f.etag, "abc123");
        assert_eq!(f.size, 4_314_233);
        assert_eq!(f.mtime, 1_796_090_400);
    }

    #[test]
    fn builds_encoded_url() {
        let cfg = WebdavConfig {
            server_url: "https://dav.jianguoyun.com/dav/".into(),
            cloud_dir: "FlyPY-Data".into(),
            ..Default::default()
        };
        assert_eq!(
            file_url(&cfg, "schemas/flypy/00_xh.wdat").unwrap(),
            "https://dav.jianguoyun.com/dav/FlyPY-Data/schemas/flypy/00_xh.wdat"
        );
    }
}
