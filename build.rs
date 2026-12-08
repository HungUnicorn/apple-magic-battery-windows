use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const CLI_BINARY_NAME: &str = "apple-magic-battery-windows";
const MANIFEST_RELATIVE_PATH: &str = "windows/apple-magic-battery-windows.exe.manifest";
const COMPANY_NAME: &str = "HungUnicorn";
const PRODUCT_NAME: &str = "Apple Magic Battery Monitor for Windows";
const FILE_DESCRIPTION: &str = "Apple Magic Keyboard and Magic Mouse 2 battery monitor";
const COPYRIGHT_NOTICE: &str = "Copyright (c) 2026 HungUnicorn. MIT License.";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={MANIFEST_RELATIVE_PATH}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let resource_script_path = out_dir.join("version_and_manifest.rc");

    fs::write(
        &resource_script_path,
        build_resource_script(&manifest_dir.join(MANIFEST_RELATIVE_PATH)),
    )
    .expect("failed to write generated resource script");

    embed_resource::compile_for(&resource_script_path, [CLI_BINARY_NAME], embed_resource::NONE)
        .manifest_required()
        .expect("failed to compile and embed Windows resources");
}

fn build_resource_script(manifest_path: &Path) -> String {
    let package_version = env::var("CARGO_PKG_VERSION").unwrap();
    let numeric_version = to_numeric_version(&package_version);
    let comma_version = numeric_version.replace('.', ",");
    let escaped_manifest_path = manifest_path.display().to_string().replace('\\', "\\\\");
    let original_filename = format!("{CLI_BINARY_NAME}.exe");

    format!(
        r#"1 24 "{escaped_manifest_path}"

1 VERSIONINFO
FILEVERSION {comma_version}
PRODUCTVERSION {comma_version}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "{COMPANY_NAME}"
      VALUE "FileDescription", "{FILE_DESCRIPTION}"
      VALUE "FileVersion", "{numeric_version}"
      VALUE "InternalName", "{CLI_BINARY_NAME}"
      VALUE "LegalCopyright", "{COPYRIGHT_NOTICE}"
      VALUE "OriginalFilename", "{original_filename}"
      VALUE "ProductName", "{PRODUCT_NAME}"
      VALUE "ProductVersion", "{package_version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

fn to_numeric_version(package_version: &str) -> String {
    let core_version = package_version
        .split(['-', '+'])
        .next()
        .unwrap_or(package_version);
    let mut components: Vec<u16> = core_version
        .split('.')
        .map(|component| component.parse().unwrap_or(0))
        .collect();
    components.resize(4, 0);
    components
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(".")
}
