//! 双检规则表：解析、简写展开、索引与匹配（纯逻辑，可原生测试）。
//!
//! 规则行以 `#` 或 `&` 分段，末尾三段恒为 `编码 / 候选位 / 替换`：
//! - `#` 行：`前缀[#后缀#编码#位#替换]`。前面可有多个前缀段（小胖简写：最后一个前缀
//!   之后才是后缀），只参与**编码双检**。
//! - `&` 行：`前缀&段1&段2&…&段N&编码&位&替换`。段数 N≥1（N=1 即旧写法）。除编码双检外，
//!   还建**联想链**索引：前缀上屏后依次联想段1、段2……；编码非空时一次补全所有段拼接的
//!   文本。编码空缺（`&&`）时只保留联想链、不进编码索引。
//!
//! 方括号语法（对齐小胖文档「简写」）：
//! - `[词1|词2]`：任选其一，**或都不选**；
//! - `[词1|词2]_`：必须取其一（`_` 紧跟右括号，本身不进文本）；
//! - 方括号可嵌套，展开按顶层 `|` 切分；
//! - 段首单字符可选标点（如 `[。]`）按**与前一段末尾互补**：前一段已以此标点结尾则不补，
//!   否则补上（同 `[，]` 前后缀互补）；
//! - 段内字面转义 `\r\n` / `\n` / `\r` / `\t` 在解析时反转义成真实控制字符——词库正文是
//!   「一行一条」的纯文本，真换行会拆断词条，只能用转义写换行（如诗句跨行）。
//!
//! 规则按 `(前缀, 编码)` 建索引；联想链按累积前缀建索引；同键由调用方按表 `priority`
//! 覆盖（高者胜、败者完全隐藏）。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// 一条已展开的双检规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DualRule {
    /// 命中后放到候选位的文本。
    pub suffix: String,
    /// 候选位（从 1 起，覆盖同名次）。
    pub pos: usize,
    /// 上屏时是否删掉已匹配的前缀。
    pub replace: bool,
    /// 原行用 `&` 分隔（兼容联想语义）。
    pub assoc: bool,
}

/// 一张双检表的运行时索引。
///
/// 同一个 `(前缀, 编码)` 可以有多条规则——词库用 `pos=1/2/…` 表达同前缀同编码下的
/// 多个候选（如 `发#髮#of#1#1` 与 `发#發#of#2#1`）。键必须映射到**规则列表**，
/// 早先的 `HashMap<key, DualRule>` 会让后写的覆盖前写的，只留最后一个候选。
#[derive(Debug, Clone, Default)]
pub struct DualTable {
    /// 编码双检索引：`(前缀, 编码)` → 候选规则。
    rules: HashMap<(String, String), Vec<DualRule>>,
    /// 联想链索引：`累积前缀` → 下一段候选（来自 `&` 行）。上屏一段后用它联下一段。
    assoc: HashMap<String, Vec<String>>,
    /// 单段联想索引：`前一段` → `下一段`（来自 `&` 行的相邻段）。
    ///
    /// `assoc` 的累积前缀会随链增长而变长，超过上屏历史上限（16 条）后拼不出来就断链；
    /// 从中间段切入时同理。这两种情况用最近若干条上屏拼接出的段走本索引兜底。
    /// 拼接严格从 `history[0]` 起，不单独拿更早的一条去查（避免末段重复联想）。
    assoc_single: HashMap<String, Vec<String>>,
    /// 联想边中 `replace=1` 的 `(命中键, 段)` 集合：联想候选上屏时据此回删前缀。
    /// 与 `assoc`/`assoc_single` 平行，默认空，经 [`Self::with_assoc_replace`] 注入。
    assoc_replace: HashSet<(String, String)>,
    history_depth: usize,
}

impl DualTable {
    /// 从 `(键, 规则)` 列表建表：同键聚合、内容完全相同的行去重（词库里有大量整行重复，
    /// 如 `无可#厚非#hzfw#1#0` 出现两次），再按 `pos` 升序稳定排序（`pos` 相同保持表内顺序）。
    pub fn new(rules: Vec<((String, String), DualRule)>, history_depth: usize) -> Self {
        Self::new_with_assoc(rules, Vec::new(), history_depth)
    }

    /// 同 [`Self::new`]，额外接收联想链 `(累积前缀, 下一段)` 列表。
    pub fn new_with_assoc(
        rules: Vec<((String, String), DualRule)>,
        assoc: Vec<(String, String)>,
        history_depth: usize,
    ) -> Self {
        Self::new_with_assoc_full(rules, assoc, Vec::new(), history_depth)
    }

    /// 同 [`Self::new_with_assoc`]，额外接收相邻段索引 `(前一段, 下一段)`。
    /// 只有走完整解析（[`parse_table_ex`]）的调用方能提供该索引；其余调用方经
    /// [`Self::new_with_assoc`] 传空表，行为与旧版一致。
    pub fn new_with_assoc_full(
        rules: Vec<((String, String), DualRule)>,
        assoc: Vec<(String, String)>,
        assoc_single: Vec<(String, String)>,
        history_depth: usize,
    ) -> Self {
        let mut grouped: HashMap<(String, String), Vec<DualRule>> = HashMap::new();
        for (key, rule) in rules {
            let group = grouped.entry(key).or_default();
            // 同键且 suffix/pos/replace/assoc 全同 ⇒ 同一条规则，只留一条（兼容旧 HashMap 的去重效果）。
            if !group.contains(&rule) {
                group.push(rule);
            }
        }
        for group in grouped.values_mut() {
            group.sort_by_key(|r| r.pos);
        }
        Self {
            rules: grouped,
            assoc: group_edges(assoc),
            assoc_single: group_edges(assoc_single),
            assoc_replace: HashSet::new(),
            history_depth,
        }
    }

    /// 注入 `replace=1` 的联想边集合（由 [`parse_table_ex`] 产出）。
    pub fn with_assoc_replace(mut self, edges: Vec<(String, String)>) -> Self {
        self.assoc_replace = edges.into_iter().collect();
        self
    }

    pub fn rule_count(&self) -> usize {
        self.rules.values().map(|v| v.len()).sum()
    }

    pub fn assoc_count(&self) -> usize {
        self.assoc.values().map(|v| v.len()).sum()
    }

    /// 按上屏历史查联想下一段。`history` 最新在前，从最长拼接开始试（同 [`Self::hit`] 口径）。
    /// 命中返回该前缀对应的全部下一段候选（多条全列），无命中返回 `None`。
    ///
    /// 累积前缀拼不出来时（长链超过上屏历史上限、或从链中间切入），退回按刚上屏的
    /// 一段（`history[0]`）查单段索引。短链仍走原路径，最长优先行为不变。
    pub fn assoc_hit(&self, history: &[String]) -> Option<&[String]> {
        let max = self.history_depth.max(32).min(history.len());
        for depth in (1..=max).rev() {
            let mut prefix = String::new();
            for part in history[..depth].iter().rev() {
                prefix.push_str(part);
            }
            if let Some(segments) = self.assoc.get(&prefix) {
                return Some(segments.as_slice());
            }
        }
        // 兜底：`&` 链里每段都是独立起点，用户可能把某一段分多次上屏
        // （「不应」+「有恨」→「不应有恨」）。这里从最近一次上屏 history[0] 起
        // 往前拼 1..N 条，用拼接结果查单段索引（原文 / 去段首标点正文）。
        // 拼接严格从 history[0] 起，绝不单独拿更早的一条去查：末段上屏后
        // history[0] 无下一段，若向前扫会命中链中前段，把末句反复联出三次。
        let max_single = self.history_depth.max(32).min(history.len());
        for depth in 1..=max_single {
            let mut prefix = String::new();
            for part in history[..depth].iter().rev() {
                prefix.push_str(part);
            }
            if let Some(segments) = self.assoc_single.get(&prefix) {
                return Some(segments.as_slice());
            }
            let bare = trim_leading_punct(&prefix);
            if bare != prefix.as_str()
                && let Some(segments) = self.assoc_single.get(bare)
            {
                return Some(segments.as_slice());
            }
        }
        None
    }

    /// 同 [`Self::assoc_hit`]，但额外返回命中边是否 `replace=1` 与命中历史深度。
    /// 回删长度由调用方按 `depth` 从「实际上屏形态」快照求和（同 `hit_with_depth` 口径）。
    pub fn assoc_hit_replace(&self, history: &[String]) -> Option<(Vec<String>, bool, usize)> {
        let max = self.history_depth.max(32).min(history.len());
        for depth in (1..=max).rev() {
            let mut prefix = String::new();
            for part in history[..depth].iter().rev() {
                prefix.push_str(part);
            }
            if let Some(segments) = self.assoc.get(&prefix) {
                let rep = segments
                    .iter()
                    .any(|s| self.assoc_replace.contains(&(prefix.clone(), s.clone())));
                return Some((segments.clone(), rep, depth));
            }
        }
        let max_single = self.history_depth.max(32).min(history.len());
        for depth in 1..=max_single {
            let mut prefix = String::new();
            for part in history[..depth].iter().rev() {
                prefix.push_str(part);
            }
            for key in [prefix.as_str(), trim_leading_punct(&prefix)] {
                if let Some(segments) = self.assoc_single.get(key) {
                    let rep = segments
                        .iter()
                        .any(|s| self.assoc_replace.contains(&(key.to_string(), s.clone())));
                    return Some((segments.clone(), rep, depth));
                }
            }
        }
        None
    }

    /// 按上屏历史查规则。`history` 最新在前；从最长拼接开始试，最长命中优先。
    ///
    /// 分多次上屏的前缀（「小」「胖」两次）按旧→新拼回「小胖」，与一次上屏同键。
    /// 同键多条时返回 `pos` 最小的首选（= 候选第一位）。
    pub fn hit(&self, history: &[String], code: &str) -> Option<&DualRule> {
        self.hit_with_depth(history, code).map(|(_, r)| r)
    }

    /// 同 [`Self::hit`]，额外返回命中的历史条数（最新前 `depth` 条拼成前缀）。
    /// `replace=1` 上屏时据此回删这段前缀。
    pub fn hit_with_depth(&self, history: &[String], code: &str) -> Option<(usize, &DualRule)> {
        self.hit_all_with_depth(history, code)
            .map(|(depth, rules)| (depth, &rules[0]))
    }

    /// 同 [`Self::hit_with_depth`]，但返回同键的**全部候选规则**（已按 `pos` 升序），
    /// 供注入端按 pos 生成多条候选。前缀命中长度仍按最长优先。
    pub fn hit_all_with_depth(
        &self,
        history: &[String],
        code: &str,
    ) -> Option<(usize, &[DualRule])> {
        let max = self.history_depth.min(history.len());
        for depth in (1..=max).rev() {
            let mut prefix = String::new();
            for part in history[..depth].iter().rev() {
                prefix.push_str(part);
            }
            if let Some(rules) = self.rules.get(&(prefix, code.to_string())) {
                return Some((depth, rules.as_slice()));
            }
        }
        None
    }
}

/// 段首的连接标点：词库把标点写在段首（如 `？人有悲欢离合`），但用户手打这段时输入的是
/// 不带标点的正文（`人有悲欢离合`）。建单段索引时给「去标点正文」也注册一份 key，
/// 才能从中段任意一句切入联下一段。
///
/// 只trim开头的连接标点，不动段内/段尾标点（如 `千里共婵娟。` 的句号要保留）。
fn trim_leading_punct(s: &str) -> &str {
    const LEADING: &str = "，。！？；：、“”‘’（）《》,.!?;:\"'()";
    s.trim_start_matches(|c| LEADING.contains(c))
}

/// 把 `(键, 值)` 边列表聚合成索引：同键候选去重、保持词库内出现顺序。
fn group_edges(edges: Vec<(String, String)>) -> HashMap<String, Vec<String>> {
    let mut grouped: HashMap<String, Vec<String>> = HashMap::new();
    for (key, value) in edges {
        let group = grouped.entry(key).or_default();
        if !group.contains(&value) {
            group.push(value);
        }
    }
    grouped
}

/// 一张表的解析结果，同时含编码双检规则与联想链边。
pub struct ParsedTable {
    pub rules: Vec<((String, String), DualRule)>,
    /// `&` 行产出的联想链边：`(累积前缀, 下一段)`。
    pub assoc: Vec<(String, String)>,
    /// `&` 行产出的单段边：`(前一段, 下一段)`，供长链/中段切入兜底。
    pub assoc_single: Vec<(String, String)>,
    /// `replace=1` 的联想边 `(命中键, 段)`，与 `assoc`/`assoc_single` 平行。
    pub assoc_replace: Vec<(String, String)>,
}

/// 解析一张双检表文件。YAML 头 `...` 之后才是正文；行首 `#` 是注释，遇到独占一行的
/// `# no comment` 后行首 `#` 转为数据（空前缀规则）。
pub fn parse_table_file_ex(path: &Path, default_pos: usize) -> ParsedTable {
    let Ok(content) = std::fs::read_to_string(path) else {
        return ParsedTable {
            rules: Vec::new(),
            assoc: Vec::new(),
            assoc_single: Vec::new(),
            assoc_replace: Vec::new(),
        };
    };
    parse_table_ex(&content, default_pos)
}

/// 只取编码规则的便捷入口（现有测试与调用方兼容）。
pub fn parse_table_file(path: &Path, default_pos: usize) -> Vec<((String, String), DualRule)> {
    parse_table_file_ex(path, default_pos).rules
}

/// 解析双检表文本。
pub fn parse_table(content: &str, default_pos: usize) -> Vec<((String, String), DualRule)> {
    parse_table_ex(content, default_pos).rules
}

/// 完整解析：产出编码规则 + 联想链。供引擎建索引用。
pub fn parse_table_ex(content: &str, default_pos: usize) -> ParsedTable {
    let normalized = wind_utils::text::normalize_input(content);
    let body = body_after_header(&normalized);
    let mut comments_on = true;
    let mut rules: Vec<((String, String), DualRule)> = Vec::new();
    let mut assoc: Vec<(String, String)> = Vec::new();
    let mut assoc_single: Vec<(String, String)> = Vec::new();
    let mut assoc_replace: Vec<(String, String)> = Vec::new();
    for raw in body.lines() {
        let line = raw.trim_end_matches('\r');
        if line.trim() == "# no comment" {
            comments_on = false;
            continue;
        }
        // 词库格式忽略行首空白，` #　#ohbm#1#1` 的 `#` 就是注释符，不再是
        // 「半角空格前缀 + 全角空格后缀」规则；这类行统一按注释跳过。
        if line.trim().is_empty() || (comments_on && line.trim_start().starts_with('#')) {
            continue;
        }
        // 一条规则内的分隔符统一：本行出现 & 即按 & 拆（小胖「& 兼容联想」写法）。
        let sep = if line.contains('&') { '&' } else { '#' };
        let parts: Vec<&str> = line.split(sep).collect();
        if parts.len() < 5 {
            continue;
        }
        let code = parts[parts.len() - 3].trim();
        let pos = parts[parts.len() - 2]
            .trim()
            .parse::<usize>()
            .unwrap_or(default_pos);
        let replace = parts[parts.len() - 1].trim() == "1";
        // 前缀 / 段不 trim：段内可能有全角空格等有效字符，trim 会误裁；只有末三段
        // （编码 / 位 / 替换）才 trim。
        if sep == '&' {
            // & 行：第一个 & 前是前缀，其后到倒数第三段全是后缀段（N≥1）。
            let prefix_pattern = parts[0];
            let segment_patterns = &parts[1..parts.len() - 3];
            // 每段段首是否为单字符可选标点块（如 `[。]`），与 segment_patterns 一一对应。
            // 展开后段数不变，故用下标对应即可。用于「可输可不输」的可选标点兜底。
            let lead_marks: Vec<Option<char>> = segment_patterns
                .iter()
                .map(|p| lead_optional_punct(p))
                .collect();
            for (prefix, segments) in expand_amp_paths(prefix_pattern, segment_patterns) {
                // 联想链：前缀 → 段1 → 段2 …，每一步的累积前缀是之前所有文本的拼接。
                // 同时记相邻单段边（前一段 → 本段）：长链超过上屏历史上限、或从中间
                // 段切入时，累积前缀拼不出来，靠它按刚上屏的一段兜底。
                let mut cumulative = prefix.clone();
                let mut prev = prefix.clone();
                for (i, seg) in segments.iter().enumerate() {
                    assoc.push((cumulative.clone(), seg.clone()));
                    if replace {
                        assoc_replace.push((cumulative.clone(), seg.clone()));
                    }
                    if !seg.is_empty() {
                        assoc_single.push((prev.clone(), seg.clone()));
                        if replace {
                            assoc_replace.push((prev.clone(), seg.clone()));
                        }
                        // 用户手打段正文时不带段首的连接标点，正文也注册一份 key，
                        // 保证从中段任意一句切入都能联下一段。
                        let bare = trim_leading_punct(&prev);
                        if !bare.is_empty() && bare != prev {
                            assoc_single.push((bare.to_string(), seg.clone()));
                            if replace {
                                assoc_replace.push((bare.to_string(), seg.clone()));
                            }
                        }
                        // 段首可选标点（如 `[。]`）可输可不输：常规展开里标点归本段
                        // （`。正文`），用户若自己输了标点，history 里前段带标点、查不到
                        // 上面的 key。这里额外注册「前段+标点 → 裸正文段」：不输标点
                        // 联带标点段，输了标点联裸正文，两种都不重复标点。
                        if let Some(Some(mark)) = lead_marks.get(i)
                            && seg.starts_with(*mark)
                        {
                            let bare_seg: String = seg.chars().skip(1).collect();
                            assoc_single.push((format!("{}{}", prev, mark), bare_seg.clone()));
                            if replace {
                                assoc_replace.push((format!("{}{}", prev, mark), bare_seg.clone()));
                            }
                            if !bare.is_empty() && bare != prev {
                                assoc_single.push((format!("{}{}", bare, mark), bare_seg.clone()));
                                if replace {
                                    assoc_replace.push((format!("{}{}", bare, mark), bare_seg));
                                }
                            }
                        }
                    }
                    cumulative.push_str(seg);
                    prev = seg.clone();
                }
                // 编码补全：编码非空时一次补全全部后缀拼接；编码空缺则只留联想链。
                if !code.is_empty() {
                    let suffix = segments.concat();
                    rules.push((
                        (prefix.clone(), code.to_string()),
                        DualRule {
                            suffix: suffix.clone(),
                            pos,
                            replace,
                            assoc: true,
                        },
                    ));
                    // 从链中间切入时也要能用同一编码补全：为每一段建 `(段, 编码)` 键，
                    // suffix 是「该段之后所有段」的拼接。配合词库 replace=0（追加），
                    // 用户输入「人有悲欢离合」+ ohbm 即得「，月有阴晴圆缺…千里共婵娟。」。
                    // 段首带连接标点的也注册去标点正文键（用户手打正文不带标点）。
                    for (i, seg) in segments.iter().enumerate() {
                        let rest: String = segments[i + 1..].concat();
                        if rest.is_empty() {
                            continue;
                        }
                        rules.push((
                            (seg.clone(), code.to_string()),
                            DualRule {
                                suffix: rest.clone(),
                                pos,
                                replace,
                                assoc: true,
                            },
                        ));
                        let bare = trim_leading_punct(seg);
                        if !bare.is_empty() && bare != seg {
                            rules.push((
                                (bare.to_string(), code.to_string()),
                                DualRule {
                                    suffix: rest,
                                    pos,
                                    replace,
                                    assoc: true,
                                },
                            ));
                        }
                    }
                }
            }
        } else {
            // # 行：多前缀简写 × 单后缀，同名可选块前后互补。
            // 空编码不再整行丢弃：按联想语义建「前缀→后缀」边（如 `笑#🤣##1#1`）。
            // 有编码时维持原编码双检语义不变。
            if code.is_empty() {
                let suffix_pattern = parts[parts.len() - 4];
                let prefix_patterns = &parts[..parts.len() - 4];
                let suffixes = expand_annotated(suffix_pattern);
                let mut prefixes: Vec<Expanded> = Vec::new();
                for pattern in prefix_patterns {
                    prefixes.extend(expand_annotated(pattern));
                }
                for (prefix, pre_marks) in &prefixes {
                    for (suffix, suf_marks) in &suffixes {
                        if !blocks_complementary(pre_marks, suf_marks) {
                            continue;
                        }
                        assoc.push((prefix.clone(), suffix.clone()));
                        assoc_single.push((prefix.clone(), suffix.clone()));
                        if replace {
                            assoc_replace.push((prefix.clone(), suffix.clone()));
                        }
                    }
                }
                continue;
            }
            let suffix_pattern = parts[parts.len() - 4];
            let prefix_patterns = &parts[..parts.len() - 4];
            let suffixes = expand_annotated(suffix_pattern);
            let mut prefixes: Vec<Expanded> = Vec::new();
            for pattern in prefix_patterns {
                prefixes.extend(expand_annotated(pattern));
            }
            for (prefix, pre_marks) in &prefixes {
                for (suffix, suf_marks) in &suffixes {
                    if !blocks_complementary(pre_marks, suf_marks) {
                        continue;
                    }
                    rules.push((
                        (prefix.clone(), code.to_string()),
                        DualRule {
                            suffix: suffix.clone(),
                            pos,
                            replace,
                            assoc: false,
                        },
                    ));
                }
            }
        }
    }
    ParsedTable {
        rules,
        assoc,
        assoc_single,
        assoc_replace,
    }
}

/// 把词库段里的字面转义还原成真实控制字符。
///
/// 正文本身按行切分，词条内部没法写真换行，故用 `\r\n` / `\n` / `\r` / `\t` 表示。
/// 只在展开后的文本上做：转义序列里没有方括号，放在展开前后都不影响简写解析，
/// 但展开后做能同时覆盖字面段与方括号里的转义。
fn unescape_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.peek() {
            // `\r\n` 是两个转义（反斜杠 r + 反斜杠 n），这里还原成真实 CR，
            // 紧随其后的 `\n` 在下一轮还原成 LF，合起来就是 CRLF；
            // 提交出口再按 commit_newline 配置归一，不在这里提前折成 LF。
            Some('r') => {
                it.next();
                out.push('\r');
            }
            Some('n') => {
                it.next();
                out.push('\n');
            }
            Some('t') => {
                it.next();
                out.push('\t');
            }
            // 未知转义 / 行尾孤立反斜杠：原样保留，不吞字符。
            _ => out.push('\\'),
        }
    }
    out
}

/// 展开一条 `&` 行的前缀 + 后缀段序列，返回多条 `(前缀, 段序列)` 路径。
///
/// 段间标点互补：后段开头的单字符标点可选块（如 `[。]`）与前一段末尾字符互补——
/// 前段已以此标点结尾则不补，否则补上。`[，]` 前后缀同名块也由同一规则覆盖。
fn expand_amp_paths(prefix_pattern: &str, segment_patterns: &[&str]) -> Vec<(String, Vec<String>)> {
    let mut paths: Vec<(String, Vec<String>)> = expand_annotated(prefix_pattern)
        .into_iter()
        .map(|(text, _)| (unescape_segment(&text), Vec::new()))
        .collect();
    for seg_pattern in segment_patterns {
        let variants = expand_annotated(seg_pattern);
        let mut next = Vec::new();
        for (prefix, segments) in &paths {
            let prev = segments
                .last()
                .map(|s| s.as_str())
                .unwrap_or(prefix.as_str());
            for (text, marks) in &variants {
                if !tail_punct_complementary(prev, marks) {
                    continue;
                }
                let mut segs = segments.clone();
                segs.push(unescape_segment(text));
                next.push((prefix.clone(), segs));
            }
        }
        paths = next;
    }
    paths
}

/// 段首是否为单字符可选标点块（如 `[。]`），是则返回该标点字符。
/// 仅认「pattern 以 `[` 开头、括号内恰好一个非字母数字字符」这一种，
/// 与 `tail_punct_complementary` 的标点判定口径一致；`[词1|词2]` 等不算。
fn lead_optional_punct(pattern: &str) -> Option<char> {
    let chars: Vec<char> = pattern.chars().collect();
    if chars.first() != Some(&'[') {
        return None;
    }
    let (inner, _) = read_group(&chars, 0);
    let mut it = inner.chars();
    match (it.next(), it.next()) {
        (Some(ch), None) if !ch.is_alphanumeric() => Some(ch),
        _ => None,
    }
}

/// 后段开头的单字符标点可选块与前段末尾互补。非标点块（如 `[四方|威风]`）不约束。
fn tail_punct_complementary(prev: &str, marks: &BTreeMap<String, bool>) -> bool {
    let last = prev.chars().last();
    for (name, chosen) in marks {
        let mut it = name.chars();
        let Some(ch) = it.next() else { continue };
        if it.next().is_some() || ch.is_alphanumeric() {
            continue;
        }
        let prev_ends = last == Some(ch);
        if *chosen == prev_ends {
            return false;
        }
    }
    true
}

/// 取 YAML 头 `...` 之后的正文；没有 `...` 时整篇都当正文。
fn body_after_header(content: &str) -> &str {
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare == "..." {
            return &content[offset + line.len()..];
        }
        offset += line.len();
    }
    content
}

#[derive(Debug, Clone)]
enum Part {
    Lit(String),
    /// name 是方括号内的原始文本（如 `，` 或 `词1|词2`），用于前后缀配对。
    Group {
        name: String,
        options: Vec<Vec<Part>>,
    },
}

/// 一次展开结果：(文本, 各可选块是否被选中)。块名取方括号内原始文本。
/// 选中状态用于前后缀同名块的「互补」配对（见 [`blocks_complementary`]）。
type Expanded = (String, BTreeMap<String, bool>);

/// 展开一段文本里的方括号简写，返回所有可能的字符串（含空串）。
///
/// 末尾的 `_` 是必选标记（小胖语法「这几个必须取其一」），本身不进文本：
/// `[千|百|万]分_` 只产「千分/百分/万分」，不产「分_」也不产空前缀。
pub fn expand_pattern(pattern: &str) -> Vec<String> {
    expand_annotated(pattern)
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

/// 同 [`expand_pattern`]，但附带每个非必选块在本次展开中是否被选中。
/// 必选块（`_`）不写入标注——它恒被选中，不参与前后缀互补判断。
fn expand_annotated(pattern: &str) -> Vec<Expanded> {
    let (body, required) = match pattern.strip_suffix('_') {
        Some(body) => (body, true),
        None => (pattern, false),
    };
    cartesian(&parse_parts(body), required)
}

/// 前后缀的同名可选块必须「恰好一边选中」（异或）：
/// `只可意会[，]&[，]不可言传` 只产 `只可意会`→`，不可言传` 与
/// `只可意会，`→`不可言传`，不产双逗号或零逗号组合。
/// 只在一边的块不约束（如 `[四方|威风]#八面` 的前缀任选块）。
fn blocks_complementary(prefix: &BTreeMap<String, bool>, suffix: &BTreeMap<String, bool>) -> bool {
    for (name, pre_chosen) in prefix {
        if let Some(suf_chosen) = suffix.get(name)
            && pre_chosen == suf_chosen
        {
            return false;
        }
    }
    true
}

fn parse_parts(s: &str) -> Vec<Part> {
    let chars: Vec<char> = s.chars().collect();
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            if !lit.is_empty() {
                parts.push(Part::Lit(std::mem::take(&mut lit)));
            }
            let (inner, next) = read_group(&chars, i);
            i = next;
            let options = split_top(&inner)
                .iter()
                .map(|opt| parse_parts(opt))
                .collect();
            parts.push(Part::Group {
                name: inner,
                options,
            });
        } else {
            lit.push(chars[i]);
            i += 1;
        }
    }
    if !lit.is_empty() {
        parts.push(Part::Lit(lit));
    }
    parts
}

/// 从 `start` 处的 `[` 读到配对 `]`，返回内部文本与右括号之后的下标。
fn read_group(chars: &[char], start: usize) -> (String, usize) {
    let mut depth = 1usize;
    let mut inner = String::new();
    let mut i = start + 1;
    while i < chars.len() {
        match chars[i] {
            '[' => {
                depth += 1;
                inner.push('[');
            }
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return (inner, i + 1);
                }
                inner.push(']');
            }
            c => inner.push(c),
        }
        i += 1;
    }
    (inner, chars.len())
}

/// 按顶层 `|` 切分，嵌套方括号内的 `|` 不切。
fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '[' => {
                depth += 1;
                cur.push(c);
            }
            ']' => {
                depth -= 1;
                cur.push(c);
            }
            '|' if depth == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn cartesian(parts: &[Part], required: bool) -> Vec<Expanded> {
    let mut out: Vec<Expanded> = vec![(String::new(), BTreeMap::new())];
    for part in parts {
        let choices: Vec<Expanded> = match part {
            Part::Lit(s) => vec![(s.clone(), BTreeMap::new())],
            Part::Group { name, options } => {
                let mut choices: Vec<Expanded> = Vec::new();
                if !required {
                    // 不选这个块：空文本，标注为未选中。
                    let mut marks = BTreeMap::new();
                    marks.insert(name.clone(), false);
                    choices.push((String::new(), marks));
                }
                for option in options {
                    for (text, mut marks) in cartesian(option, false) {
                        // 选中这个块：标注为 true（嵌套内层块标注已由递归写入）。
                        marks.insert(name.clone(), true);
                        choices.push((text, marks));
                    }
                }
                choices
            }
        };
        let mut next = Vec::with_capacity(out.len() * choices.len());
        for (base_text, base_marks) in &out {
            for (choice_text, choice_marks) in &choices {
                let mut text = base_text.clone();
                text.push_str(choice_text);
                let mut marks = base_marks.clone();
                for (k, v) in choice_marks {
                    marks.insert(k.clone(), *v);
                }
                next.push((text, marks));
            }
        }
        out = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_optional_and_required_groups() {
        let got = expand_pattern("我[还]有[一]个");
        let set: std::collections::HashSet<String> = got.into_iter().collect();
        assert_eq!(set.len(), 4);
        assert!(set.contains("我有个"));
        assert!(set.contains("我还有一个"));
        let required = expand_pattern("[千|百|万]分_");
        assert!(required.contains(&"千分".to_string()));
        assert!(required.contains(&"万分".to_string()));
        assert!(!required.contains(&"_".to_string()));
    }

    #[test]
    fn expand_nested_group() {
        let got = expand_pattern("[学[习]|小鹤]");
        assert!(got.contains(&"学习".to_string()));
        assert!(got.contains(&"学".to_string()));
        assert!(got.contains(&"小鹤".to_string()));
        assert!(got.contains(&"".to_string()));
    }

    #[test]
    fn parse_plain_and_multi_prefix_rules() {
        let text =
            "---\nname: dual\n...\n# 注释\n无可#厚非#hzfw#1#0\n我有个#我有一个#问题#wt#2#1\n";
        let rules = parse_table(text, 1);
        assert!(rules.iter().any(|((p, c), r)| p == "无可"
            && c == "hzfw"
            && r.suffix == "厚非"
            && r.pos == 1
            && !r.replace));
        assert!(rules.iter().any(|((p, c), _)| p == "我有个" && c == "wt"));
        assert!(rules.iter().any(|((p, c), _)| p == "我有一个" && c == "wt"));
        assert!(rules.iter().any(|((p, c), r)| p == "我有个"
            && c == "wt"
            && r.suffix == "问题"
            && r.pos == 2
            && r.replace));
    }

    #[test]
    fn hit_with_depth_returns_prefix_length() {
        let rules = vec![(
            ("出".to_string(), "of".to_string()),
            DualRule {
                suffix: "齣".into(),
                pos: 1,
                replace: true,
                assoc: false,
            },
        )];
        let table = DualTable::new(rules, 3);
        let (depth, rule) = table
            .hit_with_depth(&["出".to_string()], "of")
            .expect("应命中");
        assert_eq!(depth, 1);
        assert!(rule.replace);
    }

    #[test]
    fn parse_amp_separator_and_bracket_prefix() {
        let text = "---\n...\n[四方|威风]#八面#bamm#1#0\n天理循环[，]&[，]报应不爽&bybu&1&0\n";
        let rules = parse_table(text, 1);
        assert!(
            rules
                .iter()
                .any(|((p, c), r)| p == "威风" && c == "bamm" && r.suffix == "八面" && !r.assoc)
        );
        // 前后缀 `[，]` 互补：前缀无逗号则后缀补一个，前缀有逗号则后缀不带，
        // 绝不产「零逗号 / 双逗号」组合（后者会让逗号重复）。
        assert!(rules.iter().any(|((p, c), r)| p == "天理循环"
            && c == "bybu"
            && r.suffix == "，报应不爽"
            && r.assoc));
        assert!(rules.iter().any(|((p, c), r)| p == "天理循环，"
            && c == "bybu"
            && r.suffix == "报应不爽"
            && r.assoc));
        assert!(
            !rules
                .iter()
                .any(|((p, c), r)| p == "天理循环" && c == "bybu" && r.suffix == "报应不爽"),
            "不应产出零逗号组合"
        );
        assert!(
            !rules
                .iter()
                .any(|((p, c), r)| p == "天理循环，" && c == "bybu" && r.suffix == "，报应不爽"),
            "不应产出双逗号组合"
        );
    }

    #[test]
    fn complementary_comma_prefix_bkyi() {
        // 真机词条：`只可意会[，]&[，]不可言传&bkyi&1&0`。
        // 打「只可意会」+bkyi → 出「，不可言传」；已打了逗号再 bkyi → 只出「不可言传」。
        let text = "---\n...\n只可意会[，]&[，]不可言传&bkyi&1&0\n";
        let rules = parse_table(text, 1);
        assert_eq!(rules.len(), 2, "只保留两条互补规则");
        let (without, with): (Vec<_>, Vec<_>) =
            rules.iter().partition(|((p, _), _)| p == "只可意会");
        assert_eq!(without.len(), 1);
        assert_eq!(without[0].1.suffix, "，不可言传");
        assert_eq!(with.len(), 1);
        assert_eq!(with[0].0.0, "只可意会，");
        assert_eq!(with[0].1.suffix, "不可言传");
    }

    #[test]
    fn longest_history_hit_wins() {
        let rules = vec![
            (
                ("小胖".to_string(), "sr".to_string()),
                DualRule {
                    suffix: "输入法".into(),
                    pos: 1,
                    replace: false,
                    assoc: false,
                },
            ),
            (
                ("胖".to_string(), "sr".to_string()),
                DualRule {
                    suffix: "胖输入法".into(),
                    pos: 1,
                    replace: false,
                    assoc: false,
                },
            ),
        ];
        let table = DualTable::new(rules, 3);
        let history = vec!["胖".to_string(), "小".to_string()];
        assert_eq!(
            table.hit(&history, "sr").map(|r| r.suffix.as_str()),
            Some("输入法")
        );
        assert_eq!(
            table
                .hit(&["胖".to_string()], "sr")
                .map(|r| r.suffix.as_str()),
            Some("胖输入法")
        );
        assert!(table.hit(&history, "zz").is_none());
    }

    #[test]
    fn same_key_rules_survive_and_sort_by_pos() {
        // 真机数据：`发#髮#of#1#1` 与 `发#發#of#2#1` 同键，旧实现后写覆盖前写只剩「發」。
        let text = "---\n...\n发#髮#of#1#1\n发#發#of#2#1\n";
        let rules = parse_table(text, 1);
        assert_eq!(rules.len(), 2, "同键两条都要保留");
        let table = DualTable::new(rules, 1);
        let (depth, all) = table
            .hit_all_with_depth(&["发".to_string()], "of")
            .expect("应命中");
        assert_eq!(depth, 1);
        assert_eq!(
            all.iter().map(|r| r.suffix.as_str()).collect::<Vec<_>>(),
            vec!["髮", "發"],
            "按 pos 升序：1 髮、2 發"
        );
        assert_eq!(table.rule_count(), 2);
    }

    #[test]
    fn identical_duplicate_rows_collapse_to_one_candidate() {
        // 词库里整行重复很常见（如 `无可#厚非#hzfw#1#0` 出现两次），去重后仍只出一条。
        let text = "---\n...\n无可#厚非#hzfw#1#0\n无可#厚非#hzfw#1#0\n";
        let rules = parse_table(text, 1);
        assert_eq!(rules.len(), 2);
        let table = DualTable::new(rules, 1);
        assert_eq!(table.rule_count(), 1, "整行重复折叠成一条");
        let (_, all) = table
            .hit_all_with_depth(&["无可".to_string()], "hzfw")
            .expect("应命中");
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn no_comment_directive_allows_empty_prefix() {
        let text = "---\n...\n# 前缀不能以 # 开头时，注释可以正常写\n# no comment\n#后缀#abc#1#0\n";
        let rules = parse_table(text, 1);
        assert!(
            rules
                .iter()
                .any(|((p, c), r)| p.is_empty() && c == "abc" && r.suffix == "后缀")
        );
    }

    #[test]
    fn amp_chain_full_suffix_and_assoc_edges() {
        // 多段 & 行：第一段是前缀，其后全是后缀段；编码一次补全全部拼接，
        // 同时逐段建联想链。`[。]` 与前段末尾互补（前段无句号 → 补一个）。
        let text = "---\n...\n滚滚长江东逝水&，浪花淘尽英雄&[。]是非成败转头空。&青山依旧在，&都付笑谈中。&ohhc&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let full = "，浪花淘尽英雄。是非成败转头空。青山依旧在，都付笑谈中。".to_string();
        assert!(
            parsed
                .rules
                .iter()
                .any(|((p, c), r)| p == "滚滚长江东逝水" && c == "ohhc" && r.suffix == full),
            "编码一次补全全部后缀"
        );
        let edges = |prefix: &str| -> Vec<String> {
            parsed
                .assoc
                .iter()
                .filter(|(p, _)| p == prefix)
                .map(|(_, s)| s.clone())
                .collect()
        };
        assert_eq!(edges("滚滚长江东逝水"), vec!["，浪花淘尽英雄"]);
        assert_eq!(
            edges("滚滚长江东逝水，浪花淘尽英雄"),
            vec!["。是非成败转头空。"]
        );
        assert_eq!(
            edges("滚滚长江东逝水，浪花淘尽英雄。是非成败转头空。"),
            vec!["青山依旧在，"]
        );
        assert!(!edges("滚滚长江东逝水，浪花淘尽英雄，").contains(&"是非成败转头空。".to_string()));
    }

    #[test]
    fn empty_code_amp_only_assoc_no_code_rule() {
        // 编码空缺：只在联想时出后缀，不进编码索引。
        let text = "---\n...\n八仙过海[，]&[，]各显神通&&1&0\n";
        let parsed = parse_table_ex(text, 1);
        assert!(parsed.rules.is_empty(), "空编码不产编码规则");
        assert!(
            parsed
                .assoc
                .iter()
                .any(|(p, s)| p == "八仙过海" && s == "，各显神通")
        );
        assert!(
            parsed
                .assoc
                .iter()
                .any(|(p, s)| p == "八仙过海，" && s == "各显神通")
        );
    }

    #[test]
    fn literal_newline_escape_unescapes_in_amp_segments() {
        // 真机词条：段内 `\r\n` 是字面转义（词库一行一条，没法写真换行）。
        let text = "---\n...\n离离原上草&，一岁一枯荣&[。]\\r\\n野火烧不尽&，春风吹又生&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let full = "，一岁一枯荣。\r\n野火烧不尽，春风吹又生".to_string();
        assert!(
            parsed
                .rules
                .iter()
                .any(|((p, c), r)| p == "离离原上草" && c == "ohbm" && r.suffix == full),
            "字面 \\r\\n 应还原为真实 CRLF，且 [。] 按前段末尾互补补一个句号"
        );
        assert!(
            parsed
                .assoc
                .iter()
                .any(|(p, s)| p == "离离原上草，一岁一枯荣" && s == "。\r\n野火烧不尽"),
            "联想链段同样要反转义"
        );
    }

    #[test]
    fn indented_hash_line_is_comment_not_space_prefix_rule() {
        // 已放弃 ` #　#ohbm#1#1`：词库格式忽略行首空白，缩进后的 `#` 仍是注释符。
        let text = "---\n...\n #　#ohbm#1#1\nA&B&x&1&0\n";
        let parsed = parse_table_ex(text, 1);
        assert!(
            parsed
                .rules
                .iter()
                .all(|((p, c), _)| p != " " && c != "ohbm"),
            "缩进注释行不能再产半角空格前缀规则"
        );
        assert!(parsed.rules.len() == 1, "只留下正常规则");
    }

    #[test]
    fn assoc_hit_prefers_longest_history_and_lists_all() {
        let text = "---\n...\nA&B&C&x&1&0\nAB&D&y&1&0\nA&E&z&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table = DualTable::new_with_assoc(parsed.rules, parsed.assoc, 5);
        // 历史最新在前：["B","A"] 拼成 "AB" → 命中「AB→C/D」而非更短的「A→B/E」。
        let hit = table
            .assoc_hit(&["B".to_string(), "A".to_string()])
            .expect("应命中");
        assert!(hit.contains(&"C".to_string()) && hit.contains(&"D".to_string()));
        let hit = table.assoc_hit(&["A".to_string()]).expect("应命中");
        assert_eq!(hit.len(), 2, "A 下一段有 B、E 两条，全部列出");
        assert!(hit.contains(&"B".to_string()) && hit.contains(&"E".to_string()));
    }

    #[test]
    fn assoc_hit_long_chain_survives_history_cap() {
        // 18 段长链：累积前缀到第 17 段需要 19 条历史，超过上屏历史上限 16 就会断。
        // 单段索引按刚上屏的一段兜底，应能走完全部 18 段。
        let segs: Vec<String> = (1..=18).map(|i| format!("段{i}")).collect();
        let mut line = "起首".to_string();
        for s in &segs {
            line.push('&');
            line.push_str(s);
        }
        line.push_str("&code&1&0");
        let text = format!("---\n...\n{line}\n");
        let parsed = parse_table_ex(&text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        let mut history = vec!["起首".to_string()];
        for (i, expected) in segs.iter().enumerate() {
            let hit = table
                .assoc_hit(&history)
                .unwrap_or_else(|| panic!("第 {} 段断链", i + 1));
            assert_eq!(hit.first(), Some(expected), "第 {} 段联想错误", i + 1);
            history.insert(0, expected.clone());
            if history.len() > 16 {
                history.truncate(16);
            }
        }
    }

    #[test]
    fn assoc_hit_mid_chain_entry_uses_adjacent_segment() {
        // 从链中间切入（不是从头打），累积前缀拼不出来，靠单段索引联下一段。
        // 真机词条的两处切入：带标点原文段、以及用户手打的不带标点正文。
        // 词库段首带连接标点（？/。），用户实际打的是正文，单段索引两种 key 都要能命中。
        let text = "---\n...\n明月几时有&？把酒问青天&。不知天上宫阙&，今夕是何年&，何事长向别时圆&？人有悲欢离合&，月有阴晴圆缺&，此事古难全&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        // 带标点原文段切入（联想链上屏的形态）。
        let hit = table
            .assoc_hit(&["？人有悲欢离合".to_string()])
            .expect("原文段切入应命中");
        assert_eq!(hit, &["，月有阴晴圆缺"]);
        // 用户手打正文切入（不带段首标点）——真机报的正是这条不联想。
        let hit = table
            .assoc_hit(&["人有悲欢离合".to_string()])
            .expect("无标点正文切入应命中");
        assert_eq!(hit, &["，月有阴晴圆缺"]);
    }

    #[test]
    fn assoc_hit_bare_body_of_last_verse() {
        // 真机第二处：词库段是「[。]但愿人长久」→ 展开为「。但愿人长久」，
        // 用户手打「但愿人长久」应联想下一段「，千里共婵娟。」。
        let text = "---\n...\n明月几时有&，此事古难全&[。]但愿人长久&，千里共婵娟。&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        let hit = table
            .assoc_hit(&["但愿人长久".to_string()])
            .expect("无标点正文切入应命中");
        assert_eq!(hit, &["，千里共婵娟。"]);
        // 带标点原文段切入仍正常。
        let hit = table
            .assoc_hit(&["。但愿人长久".to_string()])
            .expect("原文段切入应命中");
        assert_eq!(hit, &["，千里共婵娟。"]);
    }

    #[test]
    fn assoc_hit_head_only_no_tail_repeat_and_bare_cutin() {
        // 末段上屏后 history[0] 是末段、无下一段：即便更早历史里有「但愿人长久」，
        // 也绝不能回头命中它，否则「千里共婵娟。」会被反复联出。
        let text = "---\n...\n明月几时有&[。]但愿人长久&，千里共婵娟。&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        // 手打无标点正文切入应命中。
        let hit = table
            .assoc_hit(&["但愿人长久".to_string()])
            .expect("手打正文切入应命中");
        assert_eq!(hit, &["，千里共婵娟。"]);
        // 末段已在 history[0]：此前即便有链中前段，也不得再联出末句。
        let hist = vec![
            "，千里共婵娟。".to_string(),
            "，千里共婵娟。".to_string(),
            "但愿人长久".to_string(),
        ];
        assert!(table.assoc_hit(&hist).is_none(), "末段上屏后不得再联想");
    }

    #[test]
    fn assoc_hit_optional_comma_prefix_bare_cutin() {
        // 用户新报词条：一而再[，]&再而三&zesj&1&0。手打无逗号正文切入应命中。
        let text = "---\n...\n一而再[，]&再而三&zesj&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        let hit = table
            .assoc_hit(&["一而再".to_string()])
            .expect("无逗号正文切入应命中");
        assert_eq!(hit, &["再而三"]);
    }

    #[test]
    fn assoc_single_falls_back_only_after_cumulative_miss() {
        // 兜底不改变最长优先：["B","A"] 仍命中累积键 "AB" → C/D。
        let text = "---\n...\nA&B&C&x&1&0\nAB&D&x&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        let hit = table
            .assoc_hit(&["B".to_string(), "A".to_string()])
            .expect("应命中");
        assert_eq!(hit, &["C".to_string(), "D".to_string()]);
        // "B" 不是任何累积键 → 退回单段键 "B" → "C"。
        let hit = table.assoc_hit(&["B".to_string()]).expect("应命中");
        assert_eq!(hit, &["C".to_string()]);
    }

    #[test]
    fn assoc_hit_mid_segment_split_across_commits() {
        // 真机词条：中段「不应有恨」分两次上屏（「不应」+「有恨」）也要能联下一段。
        // 旧兜底只查 history[0] 单条，拼不出整段 → 不联想；本用例锁住新的拼接兜底。
        let text = "---\n...\n明月几时有&，照无眠&[。]不应有恨&，何事长向别时圆&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        let hit = table
            .assoc_hit(&["有恨".to_string(), "不应".to_string()])
            .expect("中段分两次上屏应命中");
        assert_eq!(hit, &["，何事长向别时圆"]);
        let hit = table
            .assoc_hit(&["恨".to_string(), "有".to_string(), "不应".to_string()])
            .expect("中段分三次上屏应命中");
        assert_eq!(hit, &["，何事长向别时圆"]);
        // 回归：末段上屏后仍不得回头重复联想。
        let hist = vec!["，何事长向别时圆".to_string(), "不应".to_string()];
        assert!(table.assoc_hit(&hist).is_none(), "末段后不得再联想");
    }

    #[test]
    fn optional_punct_input_or_not_both_assoc() {
        // 真机词条：段首 `[。]` 可选标点可输可不输。
        // 不输标点 → 联想带标点的段；输了标点 → 联想不带标点的正文（不重复标点）。
        let text = "---\n...\n明月几时有&？把酒问青天&[。]不知天上宫阙&，今夕是何年&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        // 前段结尾未输句号 → 联想带句号
        let hit = table
            .assoc_hit(&["？把酒问青天".to_string()])
            .expect("未输句号应命中");
        assert_eq!(hit, &["。不知天上宫阙"]);
        // 前段结尾已输句号 → 联想不带标点的正文
        let hit = table
            .assoc_hit(&["？把酒问青天。".to_string()])
            .expect("已输句号应命中");
        assert_eq!(hit, &["不知天上宫阙"]);
        // 手打正文（无段首标点）两种形态同样生效
        let hit = table
            .assoc_hit(&["把酒问青天".to_string()])
            .expect("无标点正文应命中");
        assert_eq!(hit, &["。不知天上宫阙"]);
        let hit = table
            .assoc_hit(&["把酒问青天。".to_string()])
            .expect("带句号正文应命中");
        assert_eq!(hit, &["不知天上宫阙"]);
    }

    #[test]
    fn mid_chain_code_completion() {
        // 真机词条：从链中间切入后，仍能用同一编码补全后续全部内容。
        let text = "---\n...\n明月几时有&？把酒问青天&？人有悲欢离合&，月有阴晴圆缺&，此事古难全&[。]但愿人长久&，千里共婵娟。&ohbm&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5);
        // 链首补全全部（原有行为）
        let rule = table
            .hit(&["明月几时有".to_string()], "ohbm")
            .expect("链首应补全");
        assert_eq!(
            rule.suffix,
            "？把酒问青天？人有悲欢离合，月有阴晴圆缺，此事古难全。但愿人长久，千里共婵娟。"
        );
        // 中段补全：从「人有悲欢离合」起
        let rule = table
            .hit(&["人有悲欢离合".to_string()], "ohbm")
            .expect("中段正文应补全");
        assert_eq!(
            rule.suffix,
            "，月有阴晴圆缺，此事古难全。但愿人长久，千里共婵娟。"
        );
        // 带段首标点的原文段也能补全
        let rule = table
            .hit(&["？人有悲欢离合".to_string()], "ohbm")
            .expect("中段原文段应补全");
        assert_eq!(
            rule.suffix,
            "，月有阴晴圆缺，此事古难全。但愿人长久，千里共婵娟。"
        );
        // 末段不补全（无后续）
        assert!(table.hit(&["，千里共婵娟。".to_string()], "ohbm").is_none());
    }

    #[test]
    fn hash_line_empty_code_builds_assoc_edge() {
        let text = "---\n...\n笑#🤣##1#1\n";
        let parsed = parse_table_ex(text, 1);
        assert!(parsed.rules.is_empty(), "空编码不产编码规则");
        assert!(parsed.assoc.iter().any(|(p, s)| p == "笑" && s == "🤣"));
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5)
                .with_assoc_replace(parsed.assoc_replace);
        let (segs, rep, depth) = table
            .assoc_hit_replace(&["笑".to_string()])
            .expect("应命中");
        assert_eq!(segs, vec!["🤣".to_string()]);
        assert!(rep, "replace=1 应带出");
        assert_eq!(depth, 1);
    }

    #[test]
    fn amp_line_empty_code_assoc_carries_replace() {
        let text = "---\n...\n笑&🤣&&1&1\n";
        let parsed = parse_table_ex(text, 1);
        assert!(parsed.rules.is_empty());
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5)
                .with_assoc_replace(parsed.assoc_replace);
        let (segs, rep, _) = table
            .assoc_hit_replace(&["笑".to_string()])
            .expect("应命中");
        assert_eq!(segs, vec!["🤣".to_string()]);
        assert!(rep, "& 行 replace=1 应带出");

        let text = "---\n...\n@&qq.com&&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5)
                .with_assoc_replace(parsed.assoc_replace);
        let (segs, rep, _) = table.assoc_hit_replace(&["@".to_string()]).expect("应命中");
        assert_eq!(segs, vec!["qq.com".to_string()]);
        assert!(!rep, "replace=0 不应带出");
    }

    #[test]
    fn assoc_replace_does_not_leak_to_plain_assoc_lines() {
        let text = "---\n...\n明月几时有&？把酒问青天&&1&0\n";
        let parsed = parse_table_ex(text, 1);
        let table =
            DualTable::new_with_assoc_full(parsed.rules, parsed.assoc, parsed.assoc_single, 5)
                .with_assoc_replace(parsed.assoc_replace);
        let (_, rep, _) = table
            .assoc_hit_replace(&["明月几时有".to_string()])
            .expect("应命中");
        assert!(!rep, "replace=0 的诗句链不应标记替换");
    }
}
