// jotah update: deja en lo último jotah (jotahcli) y, si está en esta máquina, la carpeta jotahbook (git pull); sin jotahbook no baja nada de eso
// jotah no se compila acá:
// cada push a main compila jotah en github actions y lo publica como release (build-<número>, .github/workflows/release.yml)
// update mira la última release, baja el exe de esta plataforma con curl (viene con windows 10+ y macos) y corre <exe nuevo> --install
use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const REPO: &str = "1mj0t4h/jotahcli";
// el número de build lo pone el workflow al compilar; compilado a mano no hay
pub const BUILD: Option<&str> = option_env!("JOTAH_BUILD");

// el nombre del exe de esta plataforma en las releases
fn asset() -> Option<&'static str> {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => Some("jotah-windows-x64.exe"),
        ("windows", "aarch64") => Some("jotah-windows-arm64.exe"),
        ("macos", "aarch64") => Some("jotah-macos-arm64"),
        ("macos", "x86_64") => Some("jotah-macos-x64"),
        ("linux", "x86_64") => Some("jotah-linux-x64"),
        _ => None,
    }
}

fn curl() -> Command {
    let mut command = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    command.args(["-fsSL", "--retry", "2", "-H", "User-Agent: jotahcli"]);
    command
}

// el tag de la última release (build-<número>)
fn latest_tag() -> Result<String, String> {
    let output = curl()
        .arg(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("no pude correr curl: {error}"))?;
    if !output.status.success() {
        return Err("no pude ver la última versión en github (¿hay internet?)".into());
    }
    crate::pass::json_field(&String::from_utf8_lossy(&output.stdout), "tag_name").ok_or_else(|| "github no devolvió la última versión".into())
}

pub fn update() -> io::Result<i32> {
    update_book();
    Ok(match run() {
        Ok(()) => 0,
        Err(reason) => crate::fail(&reason),
    })
}

// git pull de jotahbook, si está; un error acá se muestra pero no frena la actualización de jotah
fn update_book() {
    let Ok(Some(root)) = crate::book::find() else { return };
    println!("jotahbook: git pull en {}", root.display());
    let pulled = Command::new("git").arg("-C").arg(&root).args(["pull", "--ff-only"]).status();
    match pulled {
        Ok(status) if status.success() => {}
        Ok(_) => {
            crate::fail("no pude actualizar jotahbook (¿cambios sin commitear o ramas que se separaron?); revisa git status ahí");
        }
        Err(_) => {
            crate::fail("no pude actualizar jotahbook: falta git (https://git-scm.com)");
        }
    }
}

fn run() -> Result<(), String> {
    let Some(asset) = asset() else {
        return Err(format!("no hay jotah compilado para {} {}", env::consts::OS, env::consts::ARCH));
    };
    let tag = latest_tag()?;
    let latest = tag.trim_start_matches("build-");
    if BUILD == Some(latest) {
        println!("jotah: ya tienes lo último (build {latest})");
        return Ok(());
    }
    println!("jotah: bajando build {latest}...");
    let dir = env::temp_dir().join(format!("jotah-update-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|error| format!("no pude crear {}: {error}", dir.display()))?;
    let exe: PathBuf = dir.join(if cfg!(windows) { "jotah.exe" } else { "jotah" });
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/{asset}");
    let downloaded = curl().arg("-o").arg(&exe).arg(&url).status().is_ok_and(|status| status.success());
    if !downloaded {
        return Err(format!("no pude bajar {url}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).map_err(|error| error.to_string())?;
    }
    let installed = Command::new(&exe).arg("--install").status().is_ok_and(|status| status.success());
    fs::remove_dir_all(&dir).ok();
    if !installed {
        return Err("falló la instalación del jotah nuevo".into());
    }
    println!("jotah quedó en build {latest}");
    if crate::IN_PROMPT.get().is_some() {
        println!("sal de jotah y vuelve a abrirlo para usarlo");
    }
    Ok(())
}
