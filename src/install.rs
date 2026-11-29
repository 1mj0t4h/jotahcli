// jotah --install: copia este jotah.exe a una carpeta del path, sin permisos de admin (en windows %APPDATA%\npm; en macos o linux ~/.local/bin)
// borra los lanzadores del jotah de node (jotah.cmd, jotah.ps1 y jotah, los que dicen "jotah: lanzador") para que jotah abra siempre este
// y, si existen, cambia el acceso del menú inicio (el que se ancla a la barra de tareas) y el perfil de windows terminal del jotah viejo para que abran este; el ícono queda como estaba
// jotah --uninstall lo quita
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const EXE: &str = if cfg!(windows) { "jotah.exe" } else { "jotah" };
const OLD_SHIMS: [&str; 3] = ["jotah.cmd", "jotah.ps1", "jotah"];

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn in_path(directory: &Path) -> bool {
    env::var_os("PATH").map(|value| env::split_paths(&value).any(|entry| entry == directory || same_path(&entry, directory))).unwrap_or(false)
}

fn bin_dir() -> PathBuf {
    if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| crate::home().join("AppData").join("Roaming")).join("npm")
    } else {
        crate::home().join(".local").join("bin")
    }
}

fn is_old_shim(path: &Path) -> bool {
    fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).contains("jotah: lanzador")).unwrap_or(false)
}

pub fn install() -> io::Result<i32> {
    let directory = bin_dir();
    fs::create_dir_all(&directory)?;
    let target = directory.join(EXE);
    let current = env::current_exe()?;
    if !same_path(&current, &target) {
        if target.exists() {
            // un exe que está corriendo no se puede pisar, pero sí renombrar
            let stale = env::temp_dir().join(format!("jotah-old-{}.exe", std::process::id()));
            if fs::remove_file(&target).is_err() {
                fs::rename(&target, &stale)?;
            }
        }
        fs::copy(&current, &target)?;
        println!("creado {}", target.display());
    }
    for name in OLD_SHIMS {
        let shim = directory.join(name);
        if shim != target && is_old_shim(&shim) {
            fs::remove_file(&shim)?;
            println!("borrado el lanzador viejo {}", shim.display());
        }
    }
    if in_path(&directory) {
        println!("\nlisto: abre otra terminal y escribe jotah");
    } else if cfg!(windows) {
        println!(
            "\n{0} no está en el path: [Environment]::SetEnvironmentVariable(\"Path\", [Environment]::GetEnvironmentVariable(\"Path\", \"User\") + \";{0}\", \"User\") y abre otra terminal",
            directory.display()
        );
    } else {
        println!("\n{0} no está en el path: agrega export PATH=\"{0}:$PATH\" a ~/.zshrc y abre otra terminal", directory.display());
    }
    #[cfg(windows)]
    windows::repoint(&target);
    Ok(0)
}

pub fn uninstall() -> io::Result<i32> {
    let directory = bin_dir();
    let target = directory.join(EXE);
    if target.exists() {
        if fs::remove_file(&target).is_err() {
            fs::rename(&target, env::temp_dir().join(format!("jotah-old-{}.exe", std::process::id())))?;
        }
        println!("borrado {}", target.display());
    }
    for name in OLD_SHIMS {
        let shim = directory.join(name);
        if is_old_shim(&shim) {
            fs::remove_file(&shim)?;
            println!("borrado {}", shim.display());
        }
    }
    Ok(0)
}

#[cfg(windows)]
mod windows {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn ps_string(text: &str) -> String {
        format!("'{}'", text.replace('\'', "''"))
    }

    fn json_string(text: &str) -> String {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    }

    pub fn repoint(exe: &Path) {
        let local = env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| crate::home().join("AppData").join("Local"));
        let roaming = env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| crate::home().join("AppData").join("Roaming"));
        let shortcut = roaming.join(r"Microsoft\Windows\Start Menu\Programs\jotah.lnk");
        let fragment = local.join(r"Microsoft\Windows Terminal\Fragments\jotah\jotah.json");
        let home = crate::home();
        let command = format!("\"{}\"", exe.display());
        if shortcut.exists() {
            // sigue abriendo con conhost.exe, así la ventana se agrupa bajo el ícono anclado
            let windir = env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
            let script = format!(
                "$ErrorActionPreference = 'Stop'; $link = (New-Object -ComObject WScript.Shell).CreateShortcut({}); $link.TargetPath = {}; $link.Arguments = {}; $link.WorkingDirectory = {}; $link.Save()",
                ps_string(&shortcut.display().to_string()),
                ps_string(&format!(r"{windir}\System32\conhost.exe")),
                ps_string(&command),
                ps_string(&home.display().to_string())
            );
            let status = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]).status();
            match status {
                Ok(s) if s.success() => println!("actualizado {}", shortcut.display()),
                _ => println!("no pude actualizar {}", shortcut.display()),
            }
        }
        if fragment.exists() {
            let icon = fs::read_to_string(&fragment).ok().and_then(|text| crate::pass::json_field(&text, "icon"));
            let icon_line = icon.map(|icon| format!("      \"icon\": {},\n", json_string(&icon))).unwrap_or_default();
            let text = format!(
                "{{\n  \"profiles\": [\n    {{\n      \"name\": \"jotah\",\n      \"commandline\": {},\n{icon_line}      \"startingDirectory\": {},\n      \"tabTitle\": \"jotah\",\n      \"suppressApplicationTitle\": true\n    }}\n  ]\n}}\n",
                json_string(&command),
                json_string(&home.display().to_string())
            );
            match fs::write(&fragment, text) {
                Ok(()) => println!("actualizado {}", fragment.display()),
                Err(error) => println!("no pude actualizar {}: {error}", fragment.display()),
            }
        }
    }
}
