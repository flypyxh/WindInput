//! 短语级高层 API（宿主集成入口）。
//!
//! 把「解析 → 求值 / `$SS` 展开」打包成一次调用，并提供 [`is_cmdbar_grammar`] 供宿主
//! 与旧的简单模板路径分流（对应 Go coordinator 的 phrase hook + 双路径策略 design §7.2）。
//!
//! 线程/求值：display 侧只用纯函数（[`Registry::with_builtins`]）即可；命令动作需要
//! 宿主注入 [`Services`](crate::services::Services) 后用 [`Registry::full`]。

use crate::ast::{Expr, OnError, Phrase, StringPart};
use crate::context::EvalContext;
use crate::error::Result;
use crate::eval::{ArrayExpansion, evaluate, expand_array};
use crate::parser::{self, parse};
use crate::registry::Registry;
use crate::{ActionKind, ResolvedAction};

pub use parser::is_cmdbar_grammar;

/// 一条短语求值后的形态：单候选或 `$SS` 多候选。
#[derive(Debug, Clone)]
pub enum PhraseEval {
    /// literal / template / command：单个 display + 动作链（command 才有动作）。
    Single {
        display: String,
        actions: Vec<ResolvedAction>,
        /// 动作链失败后的策略（`{on_error: …}`）；非 command 短语恒为默认值。
        on_error: OnError,
    },
    /// `$SS` 数组：组名 + 多元素。
    Array(ArrayExpansion),
}

impl PhraseEval {
    /// 便捷取首个 display（Array 取组名）。
    pub fn primary_display(&self) -> &str {
        match self {
            PhraseEval::Single { display, .. } => display,
            PhraseEval::Array(a) => &a.name,
        }
    }
}

/// 解析并求值一条短语文本。`$SS` 走 [`expand_array`]，其余走 [`evaluate`]。
pub fn evaluate_phrase(text: &str, ctx: &dyn EvalContext, reg: &Registry) -> Result<PhraseEval> {
    match parse(text)? {
        crate::Phrase::Array(a) => Ok(PhraseEval::Array(expand_array(&a, ctx, reg)?)),
        other => {
            let ev = evaluate(&other, ctx, reg)?;
            Ok(PhraseEval::Single {
                display: ev.display,
                actions: ev.actions,
                on_error: ev.on_error,
            })
        }
    }
}

/// 执行一条已求值短语的动作链（command 选中时调用）：拼接所有 [`ActionKind::Text`]
/// 的上屏文本，并按序触发 [`ActionKind::Effect`] 副作用。返回待上屏文本。
///
/// 动作在此延迟求值（按当前 `ctx`）。`on_error` 决定失败后是否继续跑余下动作；
/// 无论哪种，返回的都是**首个**错误。
///
/// ⚠️ 与宿主的 `run_command_candidate` 是两条执行路径（这里先跑完全部 Effect 再跑
/// Text，那边按源顺序逐个跑）。**新增的链语义必须两边都实现**，否则同一条词条在
/// 测试里与真机上表现不同——本仓「平行实现漂移」的经典入口。
pub fn run_actions(
    actions: &[ResolvedAction],
    ctx: &dyn EvalContext,
    reg: &Registry,
    on_error: OnError,
) -> (String, Option<crate::CmdbarError>) {
    let mut insert = String::new();
    let mut first_err = None;
    // 先 Effect（text 之前）保持与 Go 时序一致：副作用在落字前同步执行。
    for act in actions.iter().filter(|a| a.kind == ActionKind::Effect) {
        if let Err(e) = act.run(ctx, reg)
            && first_err.is_none()
        {
            first_err = Some(e);
        }
        if first_err.is_some() && on_error == OnError::Stop {
            return (insert, first_err);
        }
    }
    for act in actions.iter().filter(|a| a.kind == ActionKind::Text) {
        match act.run(ctx, reg) {
            Ok(s) => insert.push_str(&s),
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
        if first_err.is_some() && on_error == OnError::Stop {
            return (insert, first_err);
        }
    }
    (insert, first_err)
}

/// 源是不是「纯文本直通」：`$CC("标签", type("字面量"))`——恰一个动作、动作是 `type`、
/// 实参是不含插值的字符串字面量、无 modifiers（`$CC1` 带 `prefix`，故不算）。
/// 返回上屏文本（即 `type` 的实参，不是标签）；其余一律 `None`。
///
/// 给不能求值、不能执行动作的场合用（码表整句词图）：这类词条上屏什么在解析期就定了，
/// 没有副作用，可以当普通词条用；含插值 / 多动作 / Effect 动作的则不行。
pub fn plain_type_text(src: &str) -> Option<String> {
    let Ok(Phrase::Command(cmd)) = parse(src) else {
        return None;
    };
    if !cmd.modifiers.is_empty() || cmd.actions.len() != 1 {
        return None;
    }
    let Expr::Call { name, args, named } = &cmd.actions[0] else {
        return None;
    };
    if name != "type" || args.len() != 1 || !named.is_empty() {
        return None;
    }
    let Expr::StringLit(parts) = &args[0] else {
        return None;
    };
    let mut out = String::new();
    for part in parts {
        match part {
            StringPart::Text(t) => out.push_str(t),
            StringPart::Interp(_) => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `ime.rs(...)` 转码直通的解析结果（按键线程同步路径用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecodeCommand {
    /// 转码目标编码（解析期定死，可含通配符反引号占位）。
    pub code: String,
    /// `auto=N`：强制上屏第 N 个候选（1 起）；省略按正常上屏判定。
    pub auto: Option<usize>,
    /// `page=N`：重出候选后按翻页键 `]` 的语义展开卷轴或翻页，停在候选窗（0 = 不翻页）。
    pub page: usize,
    /// `rows_min=N`：展开态可见行数的临时下限（与配置 `ui.candidate.grid_rows` 取较大值，
    /// 夹在 2–10）；仅本次组合生效，离开组合恢复配置值。
    pub rows_min: Option<usize>,
    /// 本次通配查询对 `wildcard_single_only` 的按次覆盖；`None` = 沿用配置。
    /// `Some(false)` 放行词组候选，不改全局配置。
    pub wildcard_single: Option<bool>,
}

/// 源是不是「转码直通」命令：`$CC("标签", ime.rs("新编码", auto=N, page=N, wildcard_single=false))`。
///
/// 把动作链里的 `ime.rs(...)` 拆出 [`RecodeCommand`]：
/// - `code` 必须是不含插值的字符串字面量（转码目标在解析期就定死）；
/// - `auto` 是具名整数参数，1 起；省略 / 非法 / <1 一律按「走正常上屏判定」处理（`None`）；
/// - `page` 是非负整数，省略 / 非法按 0；
/// - `rows_min` 是 2 起的整数（生效时夹到 10），省略 / 非法按 `None`（不设下限）；
/// - `wildcard_single` 认 on/off、true/false、1/0、开/关；省略 / 非法按 `None`。
///
/// 给协调器在**按键线程**识别转码候选用：它要同步改写输入缓冲、重出候选（简码待选），
/// 不能在命令的异步线程里重建 composition。其余形状（多动作、含插值、非 ime.rs）返回 `None`。
/// 兼容历史写法 `ime.rs("code", auto_commit)`：裸标识符 `auto_commit` 视为 `auto` 缺省。
pub fn parse_recode_command(src: &str) -> Option<RecodeCommand> {
    let Ok(Phrase::Command(cmd)) = parse(src) else {
        return None;
    };
    // 支持恰一个 ime.rs 动作；带头部 modifiers（如 prefix）的命令体仍只看动作链。
    let [act] = &cmd.actions[..] else {
        return None;
    };
    let Expr::Call { name, args, named } = act else {
        return None;
    };
    if name != "ime.rs" {
        return None;
    }
    let Some(Expr::StringLit(parts)) = args.first() else {
        return None;
    };
    let mut code = String::new();
    for part in parts {
        match part {
            StringPart::Text(t) => code.push_str(t),
            StringPart::Interp(_) => return None,
        }
    }
    if code.is_empty() {
        return None;
    }
    // 第二位置参数兼容裸 `auto_commit`（视为走正常判定），或字符串数字（视为 auto）；
    // 具名 `auto=N` 为准。二者都给时以具名为准。
    let mut pos = match args.get(1) {
        Some(Expr::Ident(s)) if s.as_str() == "auto_commit" => None,
        Some(Expr::Number { value, .. }) if *value >= 1.0 => Some(*value as usize),
        Some(Expr::StringLit(parts)) => literal_int(parts, 1),
        _ => None,
    };
    let mut page = 0usize;
    let mut rows_min = None;
    let mut wildcard_single = None;
    for (k, v) in named {
        match k.as_str() {
            "auto" => {
                pos = match v {
                    Expr::Number { value, .. } if *value >= 1.0 => Some(*value as usize),
                    Expr::StringLit(parts) => literal_int(parts, 1),
                    _ => None,
                };
            }
            "page" => {
                page = match v {
                    Expr::Number { value, .. } if *value >= 0.0 => *value as usize,
                    Expr::StringLit(parts) => literal_int(parts, 0).unwrap_or(0),
                    _ => 0,
                };
            }
            "rows_min" => {
                rows_min = match v {
                    Expr::Number { value, .. } if *value >= 2.0 => Some(*value as usize),
                    Expr::StringLit(parts) => literal_int(parts, 2),
                    _ => None,
                };
            }
            "wildcard_single" => {
                wildcard_single = literal_bool(v);
            }
            _ => {}
        }
    }
    Some(RecodeCommand {
        code,
        auto: pos,
        page,
        rows_min,
        wildcard_single,
    })
}

/// 纯文本字符串字面量当整数解析（下限 `min`，默认 <min / 非数字 → None）。
fn literal_int(parts: &[StringPart], min: usize) -> Option<usize> {
    let mut s = String::new();
    for part in parts {
        match part {
            StringPart::Text(t) => s.push_str(t),
            StringPart::Interp(_) => return None,
        }
    }
    s.trim().parse::<usize>().ok().filter(|n| *n >= min)
}

/// 具名布尔实参解析（与 `ime.set` 的状态词表一致）；认不出返回 `None`。
fn literal_bool(expr: &Expr) -> Option<bool> {
    let raw = match expr {
        Expr::Ident(s) => s.clone(),
        Expr::StringLit(parts) => {
            let mut t = String::new();
            for part in parts {
                match part {
                    StringPart::Text(x) => t.push_str(x),
                    StringPart::Interp(_) => return None,
                }
            }
            t
        }
        _ => return None,
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "开" => Some(true),
        "off" | "false" | "0" | "关" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
#[path = "phrase_tests.rs"]
mod tests;
