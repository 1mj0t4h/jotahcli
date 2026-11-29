// guarda la versión de rust que compila jotah (rustc --version) para el comando version
use std::env;
use std::process::Command;

fn main() {
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "rustc (versión desconocida)".into());
    println!("cargo:rustc-env=JOTAH_RUSTC={version}");
    println!("cargo:rerun-if-env-changed=RUSTC");
}
