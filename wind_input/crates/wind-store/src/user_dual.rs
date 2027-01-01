//! 用户暗词条（用户自定义双检规则表）。
//!
//! 落盘位置 `<user_text_dir>/<数据方案>/dual.table.yaml`，格式与系统暗词表
//! `data/schemas/flypy/dual.dict.yaml` 同构：Rime 风格头部声明
//! `columns: [prefix, suffix, code, pos, replace]`，`...` 之后一行一条 `#` / `&` 规则。
//!
//! 与系统暗词条的冲突规则由引擎 `build_dual_lookup_table` 执行：同
//! `(prefix, code, pos)` 时用户规则胜、系统规则完全隐藏；其余系统条目保留。
//! 本模块只管用户文件的读写与导入合并，不碰引擎索引。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 文件头。与系统暗词表同列序，`body_after_header` 认独占一行的 `...`。
pub const HEADER: &str = concat!(
    "# 用户暗词条（双检规则）\n",
    "---\n",
    "name: dual\n",
    "note: \"用户双检规则\"\n",
    "columns: [prefix, suffix, code, pos, replace]\n",
    "...\n",
);

/// 某数据方案的用户暗词表路径。
pub fn path(user_text_dir: &Path, schema: &str) -> PathBuf {
    user_text_dir.join(schema).join("dual.table.yaml")
}

/// 从一条规则行提取覆盖键 `(prefix, code, pos)`。
///
/// 与 `wind_engine::dual_lookup::parse_table_ex` 的分隔与末三段口径一致：
/// 行内含 `&` 按 `&` 拆，否则按 `#` 拆；末尾三段恒为 `编码 / 位 / 替换`，
/// 只有这三段 trim（前缀与后缀段可能含有效空格）。
/// 方括号简写行的 `prefix` 取原始前缀表达式，展开后的逐条覆盖由引擎按展开键执行。
pub fn key_of(line: &str) -> Option<(String, String, usize)> {
    let line = line.trim_end_matches(['\n', '\r']);
    if line.trim().is_empty() {
        return None;
    }
    let sep = if line.contains('&') { '&' } else { '#' };
    let parts: Vec<&str> = line.split(sep).collect();
    if parts.len() < 5 {
        return None;
    }
    let code = parts[parts.len() - 3].trim();
    if code.is_empty() {
        return None;
    }
    let pos = parts[parts.len() - 2]
        .trim()
        .parse::<usize>()
        .unwrap_or(1);
    Some((parts[0].to_string(), code.to_string(), pos))
}

/// 由五个字段拼一条 `#` 规则行。调用方负责校验字段不含 `#` / `&` / 换行。
pub fn render_line(prefix: &str, suffix: &str, code: &str, pos: usize, replace: bool) -> String {
    format!(
        "{}#{}#{}#{}#{}",
        prefix,
        suffix,
        code,
        pos,
        if replace { 1 } else { 0 }
    )
}

/// 读取用户暗词表正文行；文件不存在返回空表。
pub fn read_lines(user_text_dir: &Path, schema: &str) -> anyhow::Result<Vec<String>> {
    let p = path(user_text_dir, schema);
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return Ok(Vec::new());
    };
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut body = raw;
    for line in raw.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == "..." {
            body = &raw[line.len()..];
            break;
        }
    }
    let mut comments_on = true;
    let mut out = Vec::new();
    for raw_line in body.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim() == "# no comment" {
            comments_on = false;
            continue;
        }
        if line.trim().is_empty() || (comments_on && line.trim_start().starts_with('#')) {
            continue;
        }
        out.push(line.to_string());
    }
    Ok(out)
}

/// 写入用户暗词表（含标准头）。空表也会写出文件，供「编辑文件」直接打开填写。
pub fn write_lines(user_text_dir: &Path, schema: &str, lines: &[String]) -> anyhow::Result<()> {
    let p = path(user_text_dir, schema);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut s = String::from(HEADER);
    for line in lines {
        s.push_str(line.trim_end_matches(['\n', '\r']));
        s.push('\n');
    }
    std::fs::write(&p, s)?;
    Ok(())
}

/// 按 `(prefix, code, pos)` 合并导入暗词行。
///
/// `replace = true` 先清空现有行；否则按覆盖键逐条替换：用户导入的某条与现有行
/// 前缀、编码、排序三项全同，则替换该行；没有键或键不同则追加（整行完全重复去重）。
/// 同批导入里键相同的行后写覆盖先写。
pub fn apply_import(existing: &[String], incoming: &[String], replace: bool) -> Vec<String> {
    let mut out: Vec<String> = if replace {
        Vec::new()
    } else {
        existing.to_vec()
    };
    for line in incoming {
        let line = line.trim_end_matches(['\n', '\r']).to_string();
        if line.trim().is_empty() {
            continue;
        }
        match key_of(&line) {
            Some(key) => {
                if let Some(pos) = out.iter().position(|old| key_of(old) == Some(key.clone())) {
                    out[pos] = line;
                } else {
                    out.push(line);
                }
            }
            None => {
                if !out.contains(&line) {
                    out.push(line);
                }
            }
        }
    }
    // 保序去重：同一个键在最终表里只留一条（系统表本就整行去重）。
    let mut seen_keys: HashSet<(String, String, usize)> = HashSet::new();
    let mut seen_lines: HashSet<String> = HashSet::new();
    let mut deduped = Vec::with_capacity(out.len());
    for line in out {
        match key_of(&line) {
            Some(key) => {
                if seen_keys.insert(key) {
                    deduped.push(line);
                }
            }
            None => {
                if seen_lines.insert(line.clone()) {
                    deduped.push(line);
                }
            }
        }
    }
    deduped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_of_hash_and_amp() {
        assert_eq!(
            key_of("无可#厚非#hzfw#1#0"),
            Some(("无可".into(), "hzfw".into(), 1))
        );
        assert_eq!(
            key_of("前&段1&段2&ohix&2&1"),
            Some(("前".into(), "ohix".into(), 2))
        );
        assert_eq!(key_of("bad#line"), None);
    }

    #[test]
    fn apply_import_replaces_same_triple_only() {
        let existing = vec![
            "发#髮#of#1#1".to_string(),
            "发#發#of#2#1".to_string(),
            "无可#厚非#hzfw#1#0".to_string(),
        ];
        let incoming = vec!["发#发#of#1#1".to_string()];
        let merged = apply_import(&existing, &incoming, false);
        assert_eq!(
            merged,
            vec![
                "发#发#of#1#1".to_string(),
                "发#發#of#2#1".to_string(),
                "无可#厚非#hzfw#1#0".to_string(),
            ]
        );
    }

    #[test]
    fn header_has_columns_and_separator() {
        assert!(HEADER.contains("columns: [prefix, suffix, code, pos, replace]"));
        assert!(HEADER.ends_with("...\n"));
    }
}
