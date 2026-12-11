// en el workflow de release, JOTAH_RES es res/jotah.rc compilado (datos de versión del exe de windows); si no está, no hace nada
fn main() {
    println!("cargo:rerun-if-changed=src/afk.swift");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("jotah-afk");
        let target = std::env::var("TARGET").unwrap().replace("aarch64-", "arm64-").replace("apple-darwin", "apple-macosx11.0");
        let status = std::process::Command::new("swiftc")
            .args(["-O", "-target", &target, "src/afk.swift", "-o"])
            .arg(&output)
            .status().expect("swiftc es necesario para compilar afk en macos");
        assert!(status.success(), "no se pudo compilar afk para macos");
    }
    println!("cargo:rerun-if-env-changed=JOTAH_RES");
    println!("cargo:rerun-if-env-changed=JOTAH_BUILD");
    if let Some(res) = std::env::var_os("JOTAH_RES") {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bins={}", res.to_string_lossy());
        }
    }
}
