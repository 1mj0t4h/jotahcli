// jotah update: deja jotah en lo último de main
// busca el clon local de jotahcli (la variable JOTAHCLI o las mismas carpetas que jotah book; si no está, lo clona en ~/Projects),
// hace git pull, lo compila con cargo build --release y corre jotah --install con el exe nuevo
// necesita git y rust (https://rustup.rs) en esta máquina
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NAME: &str = "jotahcli";
const ENV: &str = "JOTAHCLI";
const REPO: &str = "https://github.com/1mj0t4h/jotahcli";

// un clon de jotahcli: tiene git y un Cargo.toml del paquete jotah
fn is_clone(dir: &Path) -> bool {
    dir.join(".git").exists()
        && fs::read_to_string(dir.join("Cargo.toml")).is_ok_and(|text| text.lines().any(|line| line.replace(' ', "") == "name=\"jotah\""))
}

fn has(tool: &str) -> bool {
    Command::new(tool).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git").arg("-C").arg(dir).args(args).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

// corre el comando mostrando su salida; Err con el porqué si falla
fn step(command: &mut Command, what: &str) -> Result<(), String> {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(format!("falló {what}")),
        Err(error) => Err(format!("no pude correr {what}: {error}")),
    }
}

fn find() -> Result<Option<PathBuf>, String> {
    if let Some(value) = env::var_os(ENV).filter(|value| !value.is_empty()) {
        let dir = PathBuf::from(value);
        return if is_clone(&dir) { Ok(Some(dir)) } else { Err(format!("{ENV} apunta a {}, pero ahí no hay un clon de {NAME}", dir.display())) };
    }
    Ok(crate::local::find(NAME, is_clone))
}

pub fn update() -> io::Result<i32> {
    Ok(match run() {
        Ok(()) => 0,
        Err(reason) => crate::fail(&reason),
    })
}

fn run() -> Result<(), String> {
    if !has("git") {
        return Err("jotah update necesita git: https://git-scm.com".into());
    }
    if !has("cargo") {
        return Err("jotah update necesita rust para compilar: https://rustup.rs".into());
    }
    let dir = match find()? {
        Some(dir) => {
            println!("{NAME} en {}", dir.display());
            let before = git(&dir, &["rev-parse", "HEAD"]);
            if git(&dir, &["status", "--porcelain", "--untracked-files=no"]).is_some_and(|changes| !changes.is_empty()) {
                return Err(format!("{} tiene cambios sin commitear; guárdalos o descártalos y corre jotah update de nuevo", dir.display()));
            }
            step(Command::new("git").arg("-C").arg(&dir).args(["pull", "--ff-only"]), "git pull")?;
            if before.is_some() && before == git(&dir, &["rev-parse", "HEAD"]) {
                println!("el código ya estaba al día; igual lo compilo e instalo");
            }
            dir
        }
        None => {
            let parent = crate::local::projects_dir();
            let dir = parent.join(NAME);
            if dir.exists() {
                return Err(format!("{} existe pero no es un clon de {NAME}; pon la ruta del clon en la variable {ENV}", dir.display()));
            }
            fs::create_dir_all(&parent).map_err(|error| format!("no pude crear {}: {error}", parent.display()))?;
            println!("no encontré {NAME}; lo clono en {}", dir.display());
            step(Command::new("git").arg("clone").arg(REPO).arg(&dir), "git clone")?;
            dir
        }
    };
    step(Command::new("cargo").args(["build", "--release"]).current_dir(&dir), "cargo build --release")?;
    let exe = dir.join("target").join("release").join(if cfg!(windows) { "jotah.exe" } else { "jotah" });
    step(Command::new(&exe).arg("--install"), "jotah --install")?;
    if let Some(commit) = git(&dir, &["log", "-1", "--format=%h %s"]) {
        println!("jotah quedó en {commit}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_this_clone() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        if here.join(".git").exists() {
            assert!(is_clone(here));
        }
        assert!(!is_clone(&here.join("src")));
    }
}
