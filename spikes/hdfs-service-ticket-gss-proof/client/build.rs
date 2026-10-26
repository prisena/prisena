use std::{env, path::PathBuf, process::Command};

fn main() {
    let mit =
        env::var("PRISENA_PROOF_MIT_PREFIX").expect("explicit controlled MIT prefix required");
    let bridge =
        env::var("PRISENA_PROOF_BRIDGE_DIR").expect("explicit native bridge directory required");
    for name in ["PRISENA_PROOF_MIT_PREFIX", "PRISENA_PROOF_BRIDGE_DIR"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rustc-link-search=native={bridge}");
    println!("cargo:rustc-link-lib=dylib=prisena_service_bridge");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{bridge}");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{mit}/lib");
    println!("cargo:rustc-env=PROOF_MIT_PREFIX={mit}");
    println!("cargo:rustc-env=PROOF_BRIDGE_DIR={bridge}");
    println!("cargo:rerun-if-changed=../native/bridge.h");
    println!("cargo:rerun-if-changed=../confinement/proof_confinement.c");
    println!("cargo:rustc-check-cfg=cfg(proof_confinement)");
    let source = PathBuf::from("../confinement/proof_confinement.c");
    if source.exists() {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let object = out.join("proof_confinement.o");
        assert!(
            Command::new("cc")
                .args([
                    "-std=c11",
                    "-D_DARWIN_C_SOURCE",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-O2",
                    "-c"
                ])
                .arg(&source)
                .arg("-o")
                .arg(&object)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("ar")
                .arg("crs")
                .arg(out.join("libproof_confinement.a"))
                .arg(&object)
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=proof_confinement");
        println!("cargo:rustc-cfg=proof_confinement");
    }
}
