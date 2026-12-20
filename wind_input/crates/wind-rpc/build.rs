use std::path::{Path, PathBuf};
/// 版本唯一真源 = data/schemas/flypy.schema.toml 的 version（原样带 v，如 v1.26.12f.136）。
/// docs/VERSION 仅作缺失回退；两者皆无时由调用方回退 CARGO_PKG_VERSION / 0.0.0。
fn read_product_version(schema: &Path, fallback: &Path) -> Option<String> {
    let from_schema = std::fs::read_to_string(schema).ok().and_then(|s| {
        s.lines().find_map(|l| {
            let rest = l
                .trim()
                .strip_prefix("version")?
                .trim_start()
                .strip_prefix('=')?;
            let v = rest.trim().trim_matches('"').trim();
            (!v.is_empty()).then(|| v.to_string())
        })
    });
    from_schema.or_else(|| {
        std::fs::read_to_string(fallback)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    })
}

fn main() {
    // 产品版本唯一真源 = WindInput/docs/VERSION（与 wind_input.exe 资源、安装包一致）,
    // 供 system.* RPC 上报（system_info.version / engine / appVersion）。本 crate 位于
    // wind_input/crates/wind-rpc, 上溯三级即仓库根 WindInput。缺失时回退 CARGO_PKG_VERSION。
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let product_root = manifest_dir.join("..").join("..").join("..");
    let schema_file = product_root.join("data/schemas/flypy.schema.toml");
    let version_file = product_root.join("docs/VERSION"); // 兼容回退
    let ver = read_product_version(&schema_file, &version_file)
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into()));
    println!("cargo:rustc-env=WIND_APP_VERSION={ver}");
    println!("cargo:rerun-if-changed={}", schema_file.display());
    println!("cargo:rerun-if-changed={}", version_file.display());
}
