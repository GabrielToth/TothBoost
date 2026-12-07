use std::env;
use std::path::PathBuf;

/// Embeds the application manifest (requireAdministrator + per-monitor DPI aware)
/// into the executable when building with the MSVC linker (used by CI).
///
/// GNU/MinGW toolchains do not support merging a custom RT_MANIFEST reliably
/// (`ld` reports "multiple non-default manifests"), so on those builds the
/// process elevates itself at startup through ShellExecuteW("runas"), which is
/// handled by ElevationManager::enforce_administrator().
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("app.manifest");
    let manifest_display = manifest.display().to_string();
    let target = env::var("TARGET").unwrap_or_default();

    if target.contains("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest_display);
    }
}
