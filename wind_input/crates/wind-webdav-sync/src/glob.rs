//! 相对路径通配符：支持 `*`（段内任意字符）、`?`（单字符）、`**`（跨任意层目录）。
//! 不含 `/` 的模式按文件名匹配任意层级，含 `/` 的模式按段从头匹配；黑名单优先于白名单。

fn normalize(raw: &str) -> String {
    let s = raw.replace('\\', "/");
    let s = s.trim().trim_start_matches("./").trim_matches('/');
    s.to_ascii_lowercase()
}

/// 判断一个相对 `data/` 的路径是否匹配某条模式。
pub fn match_glob(pattern: &str, rel_path: &str) -> bool {
    let mut pat = normalize(pattern);
    if pat.is_empty() {
        return false;
    }
    // 目录模式：`schemas/` / `schemas` 视作 `schemas/**`
    if pattern.trim().ends_with('/') || !pat.contains('/') {
        if pat.ends_with('/') {
            pat.push_str("**");
        } else if !pat.contains('/') && !pat.contains('*') && !pat.contains('?') {
            pat.push_str("/**");
        }
    }
    let path = normalize(rel_path);
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if !pat.contains('/') {
        return segs.iter().any(|seg| match_segment(&pat, seg));
    }
    let parts: Vec<&str> = pat.split('/').filter(|s| !s.is_empty()).collect();
    match_segments(&parts, &segs)
}

/// 某一方向的名单判定：黑名单优先；白名单为空表示该方向全部允许。
pub fn allowed(allow: &[String], deny: &[String], rel_path: &str) -> bool {
    if deny.iter().any(|p| match_glob(p, rel_path)) {
        return false;
    }
    if allow.is_empty() {
        return true;
    }
    allow.iter().any(|p| match_glob(p, rel_path))
}

fn match_segments(pat: &[&str], segs: &[&str]) -> bool {
    let mut dp = vec![vec![false; segs.len() + 1]; pat.len() + 1];
    dp[0][0] = true;
    for i in 1..=pat.len() {
        for j in 0..=segs.len() {
            if pat[i - 1] == "**" {
                dp[i][j] = dp[i - 1][j] || (j > 0 && dp[i][j - 1]);
            } else if j > 0 {
                dp[i][j] = dp[i - 1][j - 1] && match_segment(pat[i - 1], segs[j - 1]);
            }
        }
    }
    dp[pat.len()][segs.len()]
}

fn match_segment(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut dp = vec![false; t.len() + 1];
    dp[0] = true;
    for &pc in &p {
        let mut next = vec![false; t.len() + 1];
        if pc == '*' {
            let mut seen = false;
            for j in 0..=t.len() {
                seen |= dp[j];
                next[j] = seen;
            }
        } else {
            for j in 1..=t.len() {
                if pc == '?' || pc == t[j - 1] {
                    next[j] = dp[j - 1];
                }
            }
        }
        dp = next;
    }
    dp[t.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn star_and_question() {
        assert!(match_glob("*.tmp", "a.tmp"));
        assert!(match_glob("*.tmp", "schemas/sub/a.tmp"));
        assert!(!match_glob("*.tmp", "schemas/a.wdat"));
        assert!(match_glob("config?.toml", "config1.toml"));
        assert!(!match_glob("config?.toml", "config12.toml"));
    }

    #[test]
    fn double_star_crosses_dirs() {
        assert!(match_glob("schemas/**", "schemas/flypy/00_xh.wdat"));
        assert!(!match_glob("schemas/**", "config.toml"));
        assert!(match_glob("**/user.*", "user.wdict"));
        assert!(match_glob("**/user.*", "schemas/flypy/user.wdict"));
        assert!(match_glob("schemas/", "schemas/flypy/a.yaml"));
    }

    #[test]
    fn deny_beats_allow() {
        let allow = s(&["schemas/**", "config.toml"]);
        let deny = s(&["**/user.*", "*.tmp"]);
        assert!(allowed(&allow, &deny, "schemas/flypy/00_xh.wdat"));
        assert!(!allowed(&allow, &deny, "schemas/flypy/user.wdict"));
        assert!(!allowed(&allow, &deny, "schemas/a.tmp"));
        assert!(!allowed(&allow, &deny, "other.toml"));
        assert!(allowed(&[], &deny, "other.toml"));
    }

    #[test]
    fn windows_separators_and_case() {
        assert!(match_glob("SCHEMAS/**", "schemas\\flypy\\00_xh.wdat"));
    }
}
