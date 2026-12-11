// en el workflow de release, JOTAH_RES es res/jotah.rc compilado (datos de versión del exe de windows); si no está, no hace nada
fn main() {
    println!("cargo:rerun-if-env-changed=JOTAH_RES");
    println!("cargo:rerun-if-env-changed=JOTAH_BUILD");
    if let Some(res) = std::env::var_os("JOTAH_RES") {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bins={}", res.to_string_lossy());
        }
    }
}
