//! Builds `hako-wasm`, the search and graph that run in the written pages, for `include_bytes!`.

use std::env;
use std::path::PathBuf;
use std::process::Command;

const TARGET: &str = "wasm32-unknown-unknown";

fn main() {
    let crates = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo")).join("..");
    for path in ["hako-lib", "hako-wasm", "../Cargo.toml", "../Cargo.lock"] {
        println!("cargo:rerun-if-changed={}", crates.join(path).display());
    }
    // Its own target folder: cargo holds a lock on the one this build uses.
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo"));
    let target_dir = out.join("wasm");
    let mut cargo = Command::new(env::var_os("CARGO").expect("set by cargo"));
    cargo
        .args(["build", "--package", "hako-wasm", "--profile", "wasm"])
        .args(["--target", TARGET, "--manifest-path"])
        .arg(crates.join("../Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir);
    // These are for this build's target, or are clippy's.
    for var in [
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTFLAGS",
        "CARGO_BUILD_TARGET",
        "CARGO_BUILD_RUSTFLAGS",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
    ] {
        cargo.env_remove(var);
    }
    let built = cargo.status().is_ok_and(|s| s.success());
    assert!(
        built,
        "building the pages' module failed; if the {TARGET} target is missing, \
         install it with `rustup target add {TARGET}`"
    );
    let wasm = target_dir.join(TARGET).join("wasm/hako_wasm.wasm");
    println!("cargo:rustc-env=HAKO_WASM={}", wasm.display());
}
