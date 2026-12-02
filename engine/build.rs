use sha2::{Digest, Sha256};
use std::{env, fs, process::Command};

fn main() {
    let compiler = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-vV")
        .output()
        .expect("compiler version");
    assert!(compiler.status.success());
    let mut hash = Sha256::new();
    hash.update(&compiler.stdout);
    for key in ["TARGET", "PROFILE", "CARGO_ENCODED_RUSTFLAGS"] {
        hash.update(env::var(key).unwrap_or_default());
    }
    for file in [
        "../Cargo.lock",
        "../Cargo.toml",
        "../rust-toolchain.toml",
        "Cargo.toml",
        "build.rs",
        "src/lib.rs",
        "src/main.rs",
        "src/launcher.rs",
        "src/world.rs",
        "src/ecology.rs",
        "src/evolution.rs",
        "src/observatory.rs",
        "src/planetary.rs",
        "src/recovery.rs",
        "src/evolution_run.rs",
        "src/regions.rs",
        "src/relief.rs",
        "src/challenge.rs",
        "src/commons.rs",
        "src/workshop.rs",
        "src/body.rs",
        "src/play.rs",
        "src/novel.rs",
        "src/lab.rs",
        "src/logistics.rs",
        "web/index.html",
        "web/style.css",
        "web/app.js",
        "web/evolution.html",
        "web/evolution.css",
        "web/evolution.js",
        "web/observatory.js",
        "web/network.js",
        "web/novel.html",
        "web/novel.css",
        "web/novel.js",
        "web/novel-prologue.txt",
        "web/earth-blue-marble.jpg",
        "web/body.html",
        "web/body.css",
        "web/body.js",
        "web/lab.html",
        "web/lab.css",
        "web/lab.js",
        "web/commons.html",
        "web/commons.css",
        "web/commons.js",
        "web/workshop.html",
        "web/workshop.css",
        "web/workshop.js",
        "src/store.rs",
        "src/gateway.rs",
        "src/validation.rs",
        "../design/contracts/core_contract.rs",
        "../design/specs/llm_proposal.schema.json",
    ] {
        println!("cargo:rerun-if-changed={file}");
        hash.update(file);
        hash.update(fs::read(file).expect(file));
    }
    println!("cargo:rustc-env=EE_BUILD={:x}", hash.finalize());
}
