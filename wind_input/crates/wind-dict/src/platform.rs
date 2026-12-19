//! 词库条目的 `platform` 过滤判据。
//!
//! 语义与 `wind-phrase` 的 `system.phrases.toml` 过滤完全一致（同一个文件词汇表），
//! 但本 crate 不依赖 `wind-phrase`，故在此按同一份判据实现，并加交叉测试锁定一致性。
//! 条目 `platform` 列与 `system.phrases.toml` 的 `platform` 键取值相同：
//! `""`/`all` = 全平台；`desktop` = 三种电脑；`mobile` = 手机；其余按平台名比对。

/// 本进程所在平台在词条 `platform` 字段里的名字。
///
/// 与 `wind-phrase::CURRENT_PLATFORM` 逐字对齐；Android / 鸿蒙必须先于 linux 判
/// （Android 的 target_os 是 "android"，鸿蒙是 `*-linux-ohos`）。
pub const CURRENT_PLATFORM: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "android") {
    "android"
} else if cfg!(target_env = "ohos") {
    "harmonyos"
} else if cfg!(target_os = "linux") {
    "linux"
} else {
    "other"
};

/// 平台名归一：大小写不敏感；`"darwin"` 是 `"macos"` 的旧写法（两种都可能出现）。
pub fn canonical_platform(p: &str) -> String {
    let p = p.to_lowercase();
    if p == "darwin" { "macos".into() } else { p }
}

/// 条目的 `platform` 是否适用于 `current`：缺省 / 空 / `"all"` = 全平台；
/// `"desktop"` = 三种电脑；`"mobile"` = 手机；否则按名字比对。
pub fn platform_matches(platform: Option<&str>, current: &str) -> bool {
    let Some(p) = platform else {
        return true;
    };
    let p = canonical_platform(p);
    let current = canonical_platform(current);
    match p.as_str() {
        "" | "all" => true,
        "desktop" => matches!(current.as_str(), "windows" | "macos" | "linux"),
        "mobile" => matches!(current.as_str(), "android" | "harmonyos"),
        _ => p == current,
    }
}

#[cfg(test)]
mod platform_tests {
    use super::*;

    #[test]
    fn current_platform_name_is_from_file_vocabulary() {
        let expect = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(target_os = "android") {
            "android"
        } else if cfg!(target_env = "ohos") {
            "harmonyos"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "other"
        };
        assert_eq!(CURRENT_PLATFORM, expect);
    }

    #[test]
    fn empty_and_all_match_every_platform() {
        for cur in ["windows", "macos", "linux", "android", "harmonyos", "other"] {
            assert!(platform_matches(None, cur));
            assert!(platform_matches(Some(""), cur));
            assert!(platform_matches(Some("all"), cur));
            assert!(platform_matches(Some("ALL"), cur));
        }
    }

    #[test]
    fn named_platforms_match_exactly_with_aliases() {
        assert!(platform_matches(Some("Windows"), "windows"));
        assert!(platform_matches(Some("darwin"), "macos"));
        assert!(platform_matches(Some("MacOS"), "darwin"));
        assert!(!platform_matches(Some("macos"), "linux"));
        assert!(!platform_matches(Some("linux"), "android"));
    }

    #[test]
    fn desktop_and_mobile_groups() {
        for cur in ["windows", "macos", "linux"] {
            assert!(platform_matches(Some("desktop"), cur), "{cur}");
            assert!(!platform_matches(Some("mobile"), cur), "{cur}");
        }
        for cur in ["android", "harmonyos"] {
            assert!(platform_matches(Some("mobile"), cur), "{cur}");
            assert!(!platform_matches(Some("desktop"), cur), "{cur}");
        }
    }
}
