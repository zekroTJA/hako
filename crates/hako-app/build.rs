//! Windows: embeds the exe icon (Explorer, Start menu and installer shortcuts), version info and
//! the application manifest. Does nothing on other targets.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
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
