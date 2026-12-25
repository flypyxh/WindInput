//! 轻量 WebDAV 数据源同步（安装目录 `data/` 级）。
//!
//! 配置走 `wind_config::Config` 的 `[webdav_sync]` 段（四层合并、注册表校验）；
//! 本 crate 只负责名单过滤、WebDAV HTTP、指纹比对、B2 时间策略与状态表。
//!
//! B2 时间策略（坚果云标准 WebDAV PUT 会把云端时间强制设为上传瞬间，PROPPATCH 无效）：
//! - 上传：本地 mtime 不动，保住定稿时间；状态表记云端时间与 ETag；
//! - 下载：临时文件 + 原子替换，成功后把本地 mtime 设为云端 `getlastmodified`；
//! - 自动同步：按状态表双方时间新覆盖旧；内容相同只对齐状态表，不动文件内容与 mtime。

pub mod client;
pub mod config;
pub mod glob;
pub mod state;
pub mod sync;

pub use config::{ConfigPaths, WebdavConfig, load_config};
pub use sync::{SyncMode, SyncReport, run_sync};
