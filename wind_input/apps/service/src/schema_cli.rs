//! `wind_input schema ...` 命令行：方案配置与分类（扩展）词库开关的直通入口。
//!
//! 全部经 RPC 打给运行中的 core（**仅在线**，见 `cli_util` 模块文档）：
//! - `set`/`reset` 复用设置页同一条 override 稀疏 diff 落盘路径（getConfig →
//!   改单键 → saveConfig），方案文件本体永不改写；
//! - `dict enable/disable` 走 `schema.setDictEnabled`（override 只落 `{id, enabled}`，
//!   已加载引擎热插拔即时生效）；
//! - `preset sentence` 把「整句开关 + 可选的稀疏词库启停」合并为一次原子预设，
//!   词库名由调用方显式给出，不预设任何固定分类；
//! - `dict apply` 一次原子完成任意词库的启用与停用组合（整体校验后逐个落稀疏 override）；
//! - `set`/`reset` 成功后调 `schema.invalidate` 失效引擎缓存，下次使用按新配置重建。

use serde_json::{Value, json};

use crate::cli_util::{coerce_like, format_value, json_get_path, json_set_path, rpc_online};

/// 子命令入口。`args` 为 `schema` 之后的参数。返回进程退出码。
pub fn run(args: &[String]) -> i32 {
    let r = match args.first().map(String::as_str) {
        Some("list") => cmd_list(),
        Some("get") => match args.get(1) {
            Some(id) => cmd_get(id, args.get(2).map(String::as_str)),
            None => return usage_err("get <方案id> [键]"),
        },
        Some("set") => match (args.get(1), args.get(2), args.get(3)) {
            (Some(id), Some(key), Some(raw)) => cmd_set(id, key, raw),
            _ => return usage_err("set <方案id> <键> <值>"),
        },
        Some("reset") => match args.get(1) {
            Some(id) if args.get(2).is_none() => cmd_reset(id),
            Some(_) => {
                eprintln!("暂不支持单键重置；reset 会清除该方案的全部定制（override）");
                return 2;
            }
            None => return usage_err("reset <方案id>"),
        },
        Some("rebuild") => match args.get(1) {
            None => cmd_rebuild(),
            Some(_) => {
                eprintln!("rebuild 为全量重建（不支持指定方案）：缓存指纹会在源变化时自动重建，");
                eprintln!("需要手动重建的场景（如升级后强制刷新）都应全量执行");
                return 2;
            }
        },
        Some("preset") => match args.get(1).map(String::as_str) {
            Some("sentence") => match args.get(2) {
                Some(id) => {
                    let enable = match args.get(3).map(String::as_str) {
                        None | Some("on") => true,
                        Some("off") => false,
                        Some(_) => {
                            return usage_err("preset sentence <方案id> [on|off] [词库id...]");
                        }
                    };
                    cmd_preset_sentence(id, enable, &args[4..])
                }
                None => return usage_err("preset sentence <方案id> [on|off] [词库id...]"),
            },
            _ => return usage_err("preset sentence <方案id> [on|off] [词库id...]"),
        },
        Some("dict") => match args.get(1).map(String::as_str) {
            Some("list") => match args.get(2) {
                Some(id) => cmd_dict_list(id),
                None => return usage_err("dict list <方案id>"),
            },
            Some(op @ ("enable" | "disable")) => match args.get(2) {
                Some(id) if args.len() > 3 => cmd_dict_toggle(id, &args[3..], op == "enable"),
                _ => return usage_err("dict enable|disable <方案id> <词库id> [<词库id>...]"),
            },
            Some("apply") => match args.get(2) {
                Some(id) if args.len() > 3 => parse_dict_apply_args(&args[3..])
                    .and_then(|(en, dis)| cmd_dict_apply(id, &en, &dis)),
                _ => {
                    return usage_err(
                        "dict apply <方案id> enable=<词库id...> [disable=<词库id...>]",
                    );
                }
            },
            _ => return usage_err("dict list|enable|disable|apply ..."),
        },
        Some("help") | Some("--help") | Some("-h") | None => {
            print_usage();
            return 0;
        }
        Some(other) => {
            eprintln!("未知子命令: {other}");
            print_usage();
            return 2;
        }
    };
    match r {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn print_usage() {
    eprintln!(
        "用法: wind_input schema <命令>   （需要输入法服务在线）\n\
         \n\
         命令:\n  \
         list                              列出已安装方案（* = 当前激活）\n  \
         get <方案id> [键]                 查看方案配置（含定制合并；键为点路径如 engine.codetable.min_len）\n  \
         set <方案id> <键> <值>            修改方案配置（写入定制层，方案文件不动）\n  \
         reset <方案id>                    清除该方案的全部定制，恢复方案文件默认\n  \
         rebuild                           强制重建全部词库缓存（下次使用各方案时按源重新生成）\n  \
         preset sentence <方案id> [on|off] [词库id...]\n  \
                                          切整句模式；on=开并停所给词库，off=关并启所给词库\n  \
                                          不给词库 id 时只切整句，不预设任何分类\n  \
         dict list <方案id>                列出方案的词库及启用状态\n  \
         dict enable <方案id> <词库id>...  启用分类/扩展词库（可多个，即时生效）\n  \
         dict disable <方案id> <词库id>... 停用分类/扩展词库（可多个，即时生效）\n  \
         dict apply <方案id> enable=<id...> [disable=<id...>]\n  \
                                          一次原子启停任意多个分类词库（逗号分隔，顺序不限）"
    );
}

fn usage_err(form: &str) -> i32 {
    eprintln!("用法: wind_input schema {form}");
    2
}

fn cmd_list() -> anyhow::Result<i32> {
    let items = rpc_online("schema.list", json!({}))?;
    let active = rpc_online("schema.active", json!({}))?
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(rows) = items.as_array() else {
        anyhow::bail!("schema.list 返回了意外形状");
    };
    for it in rows {
        let id = it.get("id").and_then(Value::as_str).unwrap_or("?");
        let name = it.get("name").and_then(Value::as_str).unwrap_or("");
        let etype = it.get("engineType").and_then(Value::as_str).unwrap_or("?");
        let builtin = it.get("builtin").and_then(Value::as_bool).unwrap_or(true);
        let mark = if id == active { "*" } else { " " };
        let origin = if builtin { "内置" } else { "用户" };
        println!("{mark} {id:<20} {name:<16} [{etype}] {origin}");
    }
    Ok(0)
}

/// 取合并后的方案配置；方案不存在（core 返回空对象）时报错。
fn fetch_config(id: &str) -> anyhow::Result<Value> {
    let v = rpc_online("schema.getConfig", json!({ "id": id }))?;
    if v.as_object().is_none_or(|o| o.is_empty()) {
        anyhow::bail!("方案不存在: {id}（用 `wind_input schema list` 查看可用方案）");
    }
    Ok(v)
}

fn cmd_get(id: &str, key: Option<&str>) -> anyhow::Result<i32> {
    let cfg = fetch_config(id)?;
    match key {
        None => println!("{}", serde_json::to_string_pretty(&cfg)?),
        Some(k) => match json_get_path(&cfg, k) {
            Some(v) => println!("{}", format_value(v)),
            None => anyhow::bail!("方案 {id} 配置无此键: {k}"),
        },
    }
    Ok(0)
}

fn cmd_set(id: &str, key: &str, raw: &str) -> anyhow::Result<i32> {
    // 词库开关走专门命令：dictionaries 是数组（点路径不达），且其 override
    // 必须保持 `{id, enabled}` 稀疏形态，不能经通用 set 路径触碰。
    if key == "dictionaries" || key.starts_with("dictionaries.") {
        anyhow::bail!("词库启停请用 `wind_input schema dict enable|disable {id} <词库id>`");
    }
    let mut cfg = fetch_config(id)?;
    let current = json_get_path(&cfg, key)
        .filter(|v| !v.is_null())
        .cloned()
        .ok_or_else(|| {
            anyhow::anyhow!("方案 {id} 配置无此键: {key}（用 `schema get {id}` 查看全部键）")
        })?;
    let new = coerce_like(&current, raw).map_err(|e| anyhow::anyhow!("无法设置 '{key}': {e}"))?;
    if !json_set_path(&mut cfg, key, new) {
        anyhow::bail!("写入键 {key} 失败");
    }
    // 提交前剥掉 dictionaries：合并配置里它带着 merge_dict_overrides 注入的 enabled，
    // 与 base 不等时 json_diff 会把**整份结构数组**写进 override，冻结方案的词库定义
    // （path/顺序/新增库全部透不过来）。core 的 saveConfig 现已在入口无条件剥掉
    // dictionaries、无条件回填既有稀疏开关（论坛 t281），这里的剥除是冗余的双保险，
    // 保留它无害——也让 CLI 对较旧的 core 同样安全。
    if let Some(o) = cfg.as_object_mut() {
        o.remove("dictionaries");
    }
    rpc_online("schema.saveConfig", json!({ "id": id, "cfg": cfg }))?;
    // 失效引擎缓存让改动下次使用即生效（未加载方案下安全 no-op）。
    rpc_online("schema.invalidate", json!({ "id": id }))?;
    println!("✓ {id}: {key} = {raw}（已写入定制层并刷新引擎）");
    Ok(0)
}

fn cmd_reset(id: &str) -> anyhow::Result<i32> {
    // 先确认方案存在，避免对 typo 的 id 静默返回成功。
    fetch_config(id)?;
    rpc_online("schema.resetConfig", json!({ "id": id }))?;
    rpc_online("schema.invalidate", json!({ "id": id }))?;
    println!("✓ {id}: 已清除全部定制，恢复方案文件默认");
    Ok(0)
}

fn cmd_rebuild() -> anyhow::Result<i32> {
    let v = rpc_online("schema.rebuildCache", json!({}))?;
    let removed = v.get("removed").and_then(Value::as_u64).unwrap_or(0);
    let failed = v.get("failed").and_then(Value::as_u64).unwrap_or(0);
    if failed > 0 {
        println!(
            "✓ 已清除 {removed} 个缓存文件（{failed} 个仍被占用，可稍后再次执行 rebuild 清理）"
        );
    } else {
        println!("✓ 已清除 {removed} 个缓存文件");
    }
    println!("各方案将在下次使用时按源重新生成（首次可能稍慢）");
    Ok(0)
}

/// 词库行的启用状态：主库恒开；扩展库直接用引擎的判定 [`DictSpec::is_enabled`]。
///
/// 不在这里另写一份：此前手抄的版本把「enabled 与 default_enabled 都没写」当启用，引擎却当
/// 关闭——自动识别的扩展库正是这种形态，CLI 会把一张没开的库报成「启用」。
fn dict_status(d: &Value) -> &'static str {
    let spec: wind_config::schema::DictSpec = serde_json::from_value(d.clone()).unwrap_or_default();
    if spec.default {
        "主库"
    } else if spec.is_enabled() {
        "启用"
    } else {
        "停用"
    }
}

fn cmd_dict_list(id: &str) -> anyhow::Result<i32> {
    let cfg = fetch_config(id)?;
    let Some(dicts) = cfg.get("dictionaries").and_then(Value::as_array) else {
        println!("方案 {id} 未声明词库");
        return Ok(0);
    };
    for d in dicts {
        let did = d.get("id").and_then(Value::as_str).unwrap_or("?");
        let label = d.get("label").and_then(Value::as_str).unwrap_or("");
        println!("{:<4} {did:<16} {label}", dict_status(d));
    }
    Ok(0)
}

/// 批量启用/停用一个方案的多个词库。取一次配置整体校验（词库须存在、主库
/// 不可停用），任一非法即中止不做部分应用，再逐个走 `schema.setDictEnabled`。
fn cmd_dict_toggle(id: &str, dict_ids: &[String], enable: bool) -> anyhow::Result<i32> {
    let cfg = fetch_config(id)?;
    let dicts: Vec<&Value> = cfg
        .get("dictionaries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let find = |did: &str| {
        dicts
            .iter()
            .find(|d| d.get("id").and_then(Value::as_str) == Some(did))
            .copied()
    };
    // 先整体校验：拼错的词库 id 会静默写进 override，故须逐个确认存在；
    // 主库结构上是方案的编码来源，停用等于废掉方案，一律拒绝。
    for did in dict_ids {
        let Some(d) = find(did) else {
            anyhow::bail!(
                "方案 {id} 无此词库: {did}（用 `wind_input schema dict list {id}` 查看）"
            );
        };
        if !enable && d.get("default").and_then(Value::as_bool).unwrap_or(false) {
            anyhow::bail!("{did} 是方案 {id} 的主库，不可停用");
        }
    }
    let verb = if enable { "启用" } else { "停用" };
    for did in dict_ids {
        let r = rpc_online(
            "schema.setDictEnabled",
            json!({ "id": id, "dictId": did, "enabled": enable }),
        )?;
        let live = r.get("live").and_then(Value::as_bool).unwrap_or(false);
        let note = if live {
            "（已即时生效）"
        } else {
            "（方案未加载，下次使用时生效）"
        };
        println!("✓ {id}: 词库 {did} 已{verb}{note}");
    }
    Ok(0)
}

/// 解析 `dict apply` 的 `enable=a,b disable=c,d` 参数；顺序不限，至少一项。
fn parse_dict_apply_args(args: &[String]) -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let mut enable = Vec::new();
    let mut disable = Vec::new();
    for a in args {
        let Some((k, v)) = a.split_once('=') else {
            anyhow::bail!(
                "dict apply 参数须为 enable=<词库id...> 或 disable=<词库id...>，收到 {a:?}"
            );
        };
        let ids: Vec<String> = v
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if ids.is_empty() {
            anyhow::bail!("{k}= 后缺少词库 id");
        }
        match k {
            "enable" => enable.extend(ids),
            "disable" => disable.extend(ids),
            _ => anyhow::bail!("未知词库操作 {k:?}（仅支持 enable / disable）"),
        }
    }
    if enable.is_empty() && disable.is_empty() {
        anyhow::bail!("至少需要 enable= 或 disable= 一项");
    }
    Ok((enable, disable))
}

/// 校验词库 id 存在；`check_main` 为真时同时拒绝停用主库。
fn validate_dict_ids(
    cfg: &Value,
    id: &str,
    dict_ids: &[String],
    check_main: bool,
) -> anyhow::Result<()> {
    let dicts: Vec<&Value> = cfg
        .get("dictionaries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    for did in dict_ids {
        let Some(d) = dicts
            .iter()
            .find(|d| d.get("id").and_then(Value::as_str) == Some(did.as_str()))
        else {
            anyhow::bail!("方案 {id} 无此词库: {did}");
        };
        if check_main && d.get("default").and_then(Value::as_bool).unwrap_or(false) {
            anyhow::bail!("{did} 是方案 {id} 的主库，不可停用");
        }
    }
    Ok(())
}

/// 整句预设的「开」= `sentence_input=true` + 停用所给词库；「关」= 反向。
/// 词库名完全由调用方给出，不预设任何固定分类；只做一次配置改写。
fn preset_sentence_config(
    mut cfg: Value,
    id: &str,
    enable: bool,
    dict_ids: &[String],
) -> anyhow::Result<Value> {
    const KEY: &str = "engine.codetable.sentence_input";
    let current = json_get_path(&cfg, KEY)
        .filter(|v| !v.is_null())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("方案 {id} 配置无此键: {KEY}"))?;
    let new = coerce_like(&current, if enable { "true" } else { "false" })
        .map_err(|e| anyhow::anyhow!("无法设置 '{KEY}': {e}"))?;
    if !json_set_path(&mut cfg, KEY, new) {
        anyhow::bail!("写入键 {KEY} 失败");
    }
    // 与 cmd_dict_toggle 同口径校验词库存在且不可停用主库，避免静默写进无效 id。
    validate_dict_ids(&cfg, id, dict_ids, enable)?;
    // 与 cmd_set 同口径剥掉 dictionaries（论坛 t281），防止整份结构数组写进 override。
    if let Some(o) = cfg.as_object_mut() {
        o.remove("dictionaries");
    }
    Ok(cfg)
}

/// 原子切换整句模式：一次 getConfig → 一次 saveConfig → 逐个 setDictEnabled → 一次 invalidate。
/// 原来两条 `wind.cli` 并发改同一份 override，会出现只生效一半或被覆盖的竞态。
fn cmd_preset_sentence(id: &str, enable: bool, dict_ids: &[String]) -> anyhow::Result<i32> {
    let cfg = preset_sentence_config(fetch_config(id)?, id, enable, dict_ids)?;
    rpc_online("schema.saveConfig", json!({ "id": id, "cfg": cfg }))?;
    let mut live = true;
    for did in dict_ids {
        let r = rpc_online(
            "schema.setDictEnabled",
            json!({ "id": id, "dictId": did, "enabled": !enable }),
        )?;
        live &= r.get("live").and_then(Value::as_bool).unwrap_or(false);
    }
    rpc_online("schema.invalidate", json!({ "id": id }))?;
    let label = if enable {
        "整句模式已启用"
    } else {
        "整句模式已关闭"
    };
    if dict_ids.is_empty() {
        println!("✓ {id}: {label}");
        return Ok(0);
    }
    let verb = if enable { "停用" } else { "启用" };
    let note = if live {
        String::new()
    } else {
        "（方案未加载，词库开关下次使用时生效）".into()
    };
    println!("✓ {id}: {label}，{verb}词库 {}{note}", dict_ids.join(", "));
    Ok(0)
}

/// 一次原子启停任意多个词库：整体校验 → 逐个 setDictEnabled → 一次 invalidate。
fn cmd_dict_apply(id: &str, enable: &[String], disable: &[String]) -> anyhow::Result<i32> {
    let cfg = fetch_config(id)?;
    for did in disable {
        if enable.contains(did) {
            anyhow::bail!("词库 {did} 同时出现在 enable 与 disable 中");
        }
    }
    validate_dict_ids(&cfg, id, enable, false)?;
    validate_dict_ids(&cfg, id, disable, true)?;
    let mut live = true;
    for (dict_ids, enabled) in [(enable, true), (disable, false)] {
        for did in dict_ids {
            let r = rpc_online(
                "schema.setDictEnabled",
                json!({ "id": id, "dictId": did, "enabled": enabled }),
            )?;
            live &= r.get("live").and_then(Value::as_bool).unwrap_or(false);
        }
    }
    rpc_online("schema.invalidate", json!({ "id": id }))?;
    let mut parts = Vec::new();
    if !enable.is_empty() {
        parts.push(format!("启用词库 {}", enable.join(", ")));
    }
    if !disable.is_empty() {
        parts.push(format!("停用词库 {}", disable.join(", ")));
    }
    let note = if live {
        String::new()
    } else {
        "（方案未加载，词库开关下次使用时生效）".into()
    };
    println!("✓ {id}: {}{note}", parts.join("；"));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 三态与引擎一致：两个开关都没写 ⇒ 停用（自动识别的扩展库正是这种形态）。
    #[test]
    fn dict_status_matches_engine_semantics() {
        assert_eq!(dict_status(&json!({ "id": "m", "default": true })), "主库");
        assert_eq!(dict_status(&json!({ "id": "dir:a" })), "停用");
        assert_eq!(
            dict_status(&json!({ "id": "x", "default_enabled": true })),
            "启用"
        );
        assert_eq!(
            dict_status(&json!({ "id": "x", "default_enabled": true, "enabled": false })),
            "停用"
        );
        assert_eq!(dict_status(&json!({ "id": "x", "enabled": true })), "启用");
    }
    fn sample_cfg() -> Value {
        json!({
            "engine": { "codetable": { "sentence_input": false } },
            "dictionaries": [
                { "id": "main", "default": true },
                { "id": "xz", "default_enabled": true, "enabled": true },
                { "id": "qmc", "default_enabled": false },
                { "id": "qmz", "default_enabled": false },
                { "id": "upz", "default_enabled": false }
            ]
        })
    }

    #[test]
    fn preset_sentence_on_and_off_are_symmetric() {
        let ids = vec!["xz".to_string()];
        let on = preset_sentence_config(sample_cfg(), "flypy", true, &ids).unwrap();
        assert_eq!(
            json_get_path(&on, "engine.codetable.sentence_input"),
            Some(&json!(true))
        );
        assert!(
            on.get("dictionaries").is_none(),
            "dictionaries 须剥除，不冻结方案定义"
        );
        let off = preset_sentence_config(sample_cfg(), "flypy", false, &ids).unwrap();
        assert_eq!(
            json_get_path(&off, "engine.codetable.sentence_input"),
            Some(&json!(false))
        );
        assert!(off.get("dictionaries").is_none());
    }

    #[test]
    fn preset_sentence_without_dict_ids_only_toggles_sentence() {
        let on = preset_sentence_config(sample_cfg(), "flypy", true, &[]).unwrap();
        assert_eq!(
            json_get_path(&on, "engine.codetable.sentence_input"),
            Some(&json!(true))
        );
        assert!(on.get("dictionaries").is_none());
    }

    #[test]
    fn preset_sentence_rejects_bad_dict_and_missing_key() {
        assert!(
            preset_sentence_config(sample_cfg(), "flypy", true, &["nope".to_string()]).is_err()
        );
        assert!(
            preset_sentence_config(sample_cfg(), "flypy", true, &["main".to_string()]).is_err()
        );
        let mut bad = sample_cfg();
        bad["engine"]["codetable"]
            .as_object_mut()
            .unwrap()
            .remove("sentence_input");
        assert!(preset_sentence_config(bad, "flypy", true, &["xz".to_string()]).is_err());
    }

    #[test]
    fn parse_dict_apply_args_supports_both_directions() {
        let args: Vec<String> = ["disable=qmz,upz", "enable=qmc"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (en, dis) = parse_dict_apply_args(&args).unwrap();
        assert_eq!(en, vec!["qmc"]);
        assert_eq!(dis, vec!["qmz", "upz"]);
        assert!(parse_dict_apply_args(&["qmc".to_string()]).is_err());
        assert!(parse_dict_apply_args(&["enable=".to_string()]).is_err());
    }
}
