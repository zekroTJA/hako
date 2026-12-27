//! Windows: embeds the exe icon (Explorer, Start menu and installer shortcuts), version info and
//! the application manifest.
//! macOS: links the part of clang's runtime that llama.cpp needs.
//! Does nothing on other targets.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => windows(),
        Ok("macos") => macos(),
        _ => {}
    }
}

fn windows() {
    let version = env!("CARGO_PKG_VERSION");
    let res = rune_update::win_install::resources::Resources::new(
        "../../packaging/windows/hako.ico".as_ref(),
        "../../packaging/windows/hako.exe.manifest".as_ref(),
        "hako.exe",
        version,
    )
    .names("Hako", "Hako", "Hako");
    if let Err(e) = rune_update::win_install::resources::embed(&res) {
        panic!("embedding Windows resources: {e}");
    }
}

/// llama.cpp checks at runtime whether macOS is new enough for some of Metal's features. That takes
/// `__isPlatformVersionAtLeast` from clang's runtime, which rustc doesn't link. Rust's standard library
/// has one too, but it gets lost in link-time optimization, so without this only release builds fail to link.
fn macos() {
    const LIB: &str = "libclang_rt.osx.a";
    let out = std::process::Command::new("xcrun")
        .args(["clang", &format!("--print-file-name={LIB}")])
        .output()
        .expect("running clang, which comes with Xcode's command line tools");
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    // clang prints just the name when it doesn't have the file.
    assert!(std::path::Path::new(&path).is_file(), "clang has no {LIB}");
    println!("cargo:rustc-link-arg-bins={path}");
}
