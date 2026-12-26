//! `wind_input webdav ...`：数据源 `data/` 级 WebDAV 同步的直通入口与定时同步循环。

use std::time::{Duration, Instant};

use wind_config::Config;
use wind_webdav_sync::{
    ConfigPaths, SyncMode,
    client::{agent, ensure_remote_dirs, propfind},
    config::{load_config, set_user_config},
    run_sync,
    state::SyncState,
};

/// 子命令入口。`args` 为 `webdav` 之后的参数，返回进程退出码。
pub fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("upload") => execute(SyncMode::Upload),
        Some("download") => execute(SyncMode::Download),
        Some("auto") => match args.get(1).map(String::as_str) {
            None => {
                match Config::load(Config::data_dir().as_deref()) {
                    Ok(cfg) => println!(
                        "WebDAV 定时同步: {}（间隔 {} 分钟）",
                        if cfg.webdav_sync.auto_enabled {
                            "开启"
                        } else {
                            "关闭"
                        },
                        cfg.webdav_sync.interval_minutes
                    ),
                    Err(e) => {
                        eprintln!("读取配置失败: {e}");
                        return 1;
                    }
                }
                0
            }
            Some(mode) => match set_user_config("auto_enabled", mode) {
                Ok(()) => {
                    println!(
                        "WebDAV 定时同步已{}",
                        if is_on(mode) { "开启" } else { "关闭" }
                    );
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            },
        },
        Some("set") => cmd_set(&args[1..]),
        Some("status") => cmd_status(),
        Some("test") => cmd_test(),
        Some("help") | Some("--help") | Some("-h") | None => {
            print_usage();
            0
        }
        Some(other) => {
            eprintln!("未知子命令: {other}");
            print_usage();
            2
        }
    }
}

fn print_usage() {
    eprintln!(
        "用法: wind_input webdav <命令>\n\
         \n\
         命令:\n  \
         upload                  手动上传：覆盖云端差异文件，本地文件时间不动\n  \
         download                手动下载：覆盖本地差异文件，本地时间设为云端时间\n  \
         auto [on|off]           查看/开关定时自动同步\n  \
         set KEY=VALUE [...]     修改 [webdav_sync] 配置项（给空值即清空）\n  \
         status                  查看配置与同步状态\n  \
         test                    测试 WebDAV 连接（PROPFIND）\n\
         \n\
         可设项: server_url username password cloud_dir diydata_dir sync_roots\n  \
                 auto_enabled interval_minutes upload_allow upload_deny\n  \
                 download_allow download_deny\n\
         \n\
         名单用逗号/分号分隔，相对云端 cloud_dir（根前缀 data/、userdata/、diydata/），支持 * ? **，黑名单优先"
    );
}

fn is_on(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "on" | "true" | "1" | "yes"
    )
}

fn execute(mode: SyncMode) -> i32 {
    let paths = match ConfigPaths::resolve() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    match run_sync(mode, &paths) {
        Ok(report) => {
            println!("{}", report.summary());
            if report.errors.is_empty() { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("WebDAV 同步失败: {e}");
            1
        }
    }
}

fn cmd_set(items: &[String]) -> i32 {
    if items.is_empty() {
        eprintln!("用法: wind_input webdav set KEY=VALUE [KEY=VALUE ...]");
        return 2;
    }
    for item in items {
        let Some((key, value)) = item.split_once('=') else {
            eprintln!("参数须为 KEY=VALUE 形式: {item}");
            return 2;
        };
        if let Err(e) = set_user_config(key.trim(), value) {
            eprintln!("{e}");
            return 1;
        }
        println!("{key} 已更新");
    }
    0
}

fn cmd_status() -> i32 {
    let paths = match ConfigPaths::resolve() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let cfg = match load_config(&paths) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let state = SyncState::load(&paths.state);
    println!("服务器:     {}", cfg.server_url);
    println!("云端目录:   {}", cfg.cloud_dir);
    println!("账号:       {}", cfg.username);
    println!(
        "应用密码:   {}",
        if cfg.password.is_empty() {
            "未设置"
        } else {
            "已设置"
        }
    );
    println!(
        "定时同步:   {}（间隔 {} 分钟）",
        if cfg.auto_enabled { "开启" } else { "关闭" },
        cfg.interval_minutes
    );
    println!("本地目录:   {}", paths.data_dir.display());
    println!("userdata:   {}", paths.userdata_dir.display());
    println!(
        "diydata:    {}",
        paths
            .diydata_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "未设置".into())
    );
    println!("同步根:     {:?}", cfg.sync_roots);
    println!("上传白名单: {:?}", cfg.upload_allow);
    println!("上传黑名单: {:?}", cfg.upload_deny);
    println!("下载白名单: {:?}", cfg.download_allow);
    println!("下载黑名单: {:?}", cfg.download_deny);
    println!("已记账文件: {}", state.files.len());
    0
}

/// 验证服务器、凭据与云端目录；目录不存在时按设定名 MKCOL 建立。
fn cmd_test() -> i32 {
    let paths = match ConfigPaths::resolve() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let cfg = match load_config(&paths) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    match propfind(&agent(), &cfg) {
        Ok((files, true)) => {
            println!(
                "连接成功：云端文件夹「{}」已存在，文件 {} 个",
                cfg.cloud_dir,
                files.len()
            );
            0
        }
        Ok((_, false)) => match ensure_remote_dirs(&agent(), &cfg, &[]) {
            Ok(()) => match propfind(&agent(), &cfg) {
                Ok((files, _)) => {
                    println!(
                        "连接成功：已创建云端文件夹「{}」，文件 {} 个",
                        cfg.cloud_dir,
                        files.len()
                    );
                    0
                }
                Err(e) => {
                    eprintln!("创建后复查失败: {e}");
                    1
                }
            },
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        Err(e) => {
            eprintln!("连接失败: {e}");
            1
        }
    }
}

/// 服务启动时拉起定时同步线程：每分钟检查一次配置，到点才执行自动同步。
///
/// 不依赖 core RPC：每次直接读四层合并配置，故通过直通命令或设置界面改完后立即生效，
/// 无需重启服务。凭据未填或自动开关关闭时静默跳过。
pub fn start_auto_loop() {
    let _ = std::thread::Builder::new()
        .name("webdav-auto".into())
        .spawn(|| {
            let mut last_run: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_secs(60));
                let Ok(cfg) = Config::load(Config::data_dir().as_deref()) else {
                    continue;
                };
                let wc = cfg.webdav_sync;
                if !wc.auto_enabled || wc.username.trim().is_empty() || wc.password.is_empty() {
                    last_run = None;
                    continue;
                }
                let interval = Duration::from_secs((wc.interval_minutes.max(1) as u64) * 60);
                let due = match last_run {
                    None => {
                        last_run = Some(Instant::now());
                        false
                    }
                    Some(t) => t.elapsed() >= interval,
                };
                if !due {
                    continue;
                }
                if let Ok(paths) = ConfigPaths::resolve()
                    && let Ok(report) = run_sync(SyncMode::Auto, &paths)
                {
                    tracing::debug!("webdav auto: {}", report.summary());
                }
                last_run = Some(Instant::now());
            }
        });
}
