// 为 wind_input_sync.exe 嵌入 Windows 资源：图标 / 版本信息 / manifest，任务管理器里显示
// 「小鹤音形同步服务」而不是光秃的文件名。版本号与核心同取 docs/VERSION（见 service/build.rs）。
// 资源仅 Windows 目标嵌入；产品版本号各平台都注入为 WIND_APP_VERSION。

use std::path::{Path, PathBuf};
/// 版本唯一真源 = data/schemas/flypy.schema.toml 的 version（原样带 v，如 v1.26.12f.136）。
/// docs/VERSION 仅作缺失回退；两者皆无时由调用方回退 CARGO_PKG_VERSION / 0.0.0。
fn read_product_version(schema: &Path, fallback: &Path) -> Option<String> {
    let from_schema = std::fs::read_to_string(schema).ok().and_then(|s| {
        s.lines().find_map(|l| {
            let rest = l.trim().strip_prefix("version")?.trim_start().strip_prefix('=')?;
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
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // wind_input/apps/sync → 仓库根 WindInput
    let product_root = manifest_dir.join("..").join("..").join("..");
    let schema_file = product_root.join("data/schemas/flypy.schema.toml");
    let version_file = product_root.join("docs/VERSION"); // 兼容回退
    let icon = product_root.join("wind_tsf/res/wind_input.ico");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", schema_file.display());
    println!("cargo:rerun-if-changed={}", version_file.display());
    println!("cargo:rerun-if-changed={}", icon.display());

    let ver_str = read_product_version(&schema_file, &version_file)
        .unwrap_or_else(|| "0.0.0".to_string());
    // 设备名册上报的版本（各平台都要）
    println!("cargo:rustc-env=WIND_APP_VERSION={ver_str}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let core = ver_str.split('-').next().unwrap_or("0.0.0");
    // 逐段剥非数字（v1→1、12f→12、136→136），展示串保持原样。
    let mut it = core.split('.').map(|s| {
        let digits: String = s
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<u16>().unwrap_or(0)
    });
    let (maj, min, pat) = (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    );
    let ver_u64 = ((maj as u64) << 48) | ((min as u64) << 32) | ((pat as u64) << 16);

    // 无界面的后台进程：只要 asInvoker 与 win10 兼容声明，不需要 DPI 感知。
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity type="win32" name="com.windinput.sync" version="1.0.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#;

    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon.to_str().expect("icon 路径含非 UTF-8"));
    res.set("ProductName", "小鹤音形");
    res.set("CompanyName", "小鹤音形");
    res.set("FileDescription", "小鹤音形同步服务");
    res.set("InternalName", "wind_input_sync");
    res.set("OriginalFilename", "wind_input_sync.exe");
    res.set("LegalCopyright", "Copyright © 小鹤音形");
    res.set("ProductVersion", &ver_str);
    res.set("FileVersion", &ver_str);
    res.set_version_info(winresource::VersionInfo::FILEVERSION, ver_u64);
    res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, ver_u64);
    res.set_manifest(manifest);

    if let Err(e) = res.compile() {
        // 不致命：缺资源不影响功能，仅图标/版本元数据缺失。
        println!("cargo:warning=Windows 资源嵌入失败: {e}");
    }
}
