// jotah book: busca la carpeta jotahbook en esta máquina, escribe jotahbook/book.html con todos sus .md adentro y lo abre en google chrome
// sin servidor ni puertos: es un solo html que se abre como archivo; el visor (book.html) va dentro de jotah y renderiza el markdown sin internet
// jotahbook es privado y solo está en la máquina de jotah: si no aparece, se dice en consola y no se abre nada
// dónde busca: la variable JOTAHBOOK, la carpeta actual o una de sus padres si se llama jotahbook,
// y jotahbook dentro de la carpeta actual, su padre y las carpetas habituales de proyectos del usuario
// no mete archivos ocultos (.git, .env) ni nada que no sea .md
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PAGE: &str = include_str!("book.html");
const NAME: &str = "jotahbook";
const ENV: &str = "JOTAHBOOK";
const OUTPUT: &str = "book.html";

fn is_book(dir: &Path) -> bool {
    dir.is_dir() && dir.join("book").is_dir()
}

// Ok(Some) la encontró; Ok(None) no está; Err si JOTAHBOOK apunta a una carpeta que no sirve
fn find() -> Result<Option<PathBuf>, String> {
    if let Some(value) = env::var_os(ENV).filter(|value| !value.is_empty()) {
        let dir = PathBuf::from(value);
        return if is_book(&dir) {
            Ok(Some(dir))
        } else {
            Err(format!("{ENV} apunta a {}, pero ahí no hay una carpeta {NAME} con book adentro", dir.display()))
        };
    }
    Ok(crate::local::find(NAME, is_book))
}

pub fn book() -> io::Result<i32> {
    let root = match find() {
        Ok(Some(dir)) => dir,
        Ok(None) => {
            return Ok(crate::fail(&format!(
                "la carpeta {NAME} no está en esta computadora; si la tienes en otro lado, pon su ruta en la variable {ENV}"
            )))
        }
        Err(reason) => return Ok(crate::fail(&reason)),
    };
    let mut files = Vec::new();
    list(&root, &root, &mut files);
    files.sort();
    let output = root.join(OUTPUT);
    fs::write(&output, page(&root, &files))?;
    println!("{} ({} archivos)", output.display(), files.len());
    open_chrome(&output);
    Ok(0)
}

// el visor con los .md adentro, como un objeto {ruta: texto}
fn page(root: &Path, files: &[String]) -> String {
    let entries: Vec<String> = files
        .iter()
        .filter_map(|file| fs::read_to_string(root.join(file)).ok().map(|text| format!("{}:{}", json_string(file), json_string(&text))))
        .collect();
    PAGE.replacen("/*JOTAH_FILES*/{}", &format!("{{{}}}", entries.join(",")), 1)
}

// google chrome si está; si no, el navegador por defecto
fn open_chrome(file: &Path) {
    let opened = if cfg!(windows) {
        let dirs = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];
        let chrome = dirs
            .iter()
            .filter_map(env::var_os)
            .map(|dir| PathBuf::from(dir).join(r"Google\Chrome\Application\chrome.exe"))
            .find(|path| path.is_file());
        match chrome {
            Some(chrome) => spawn(Command::new(chrome).arg(file)),
            None => false,
        }
    } else if cfg!(target_os = "macos") {
        run(Command::new("open").args(["-a", "Google Chrome"]).arg(file))
    } else {
        ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"].iter().any(|chrome| spawn(Command::new(chrome).arg(file)))
    };
    if opened {
        return;
    }
    println!("no encontré google chrome; lo abro en el navegador por defecto");
    let fallback = if cfg!(windows) {
        run(Command::new("cmd").args(["/C", "start", ""]).arg(file))
    } else if cfg!(target_os = "macos") {
        run(Command::new("open").arg(file))
    } else {
        spawn(Command::new("xdg-open").arg(file))
    };
    if !fallback {
        println!("ábrelo a mano: {}", file.display());
    }
}

fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

fn spawn(command: &mut Command) -> bool {
    quiet(command).spawn().is_ok()
}

fn run(command: &mut Command) -> bool {
    quiet(command).status().is_ok_and(|status| status.success())
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules" || name == "target"
}

// todos los .md del book, con / como separador
fn list(root: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if hidden(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            list(root, &path, files);
        } else if kind.is_file() && name.to_lowercase().ends_with(".md") {
            if let Ok(relative) = path.strip_prefix(root) {
                let parts: Vec<String> = relative.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
                files.push(parts.join("/"));
            }
        }
    }
}

fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            // dentro de un <script>: que ningún .md pueda cerrarlo
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_only_markdown_outside_hidden_folders() {
        let root = env::temp_dir().join(format!("jotah-book-test-{}", std::process::id())).join(NAME);
        fs::create_dir_all(root.join("book")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("book").join("día.md"), "# hola </script><script>x()</script>").unwrap();
        fs::write(root.join(".git").join("notas.md"), "secreto").unwrap();
        fs::write(root.join(".env"), "secreto").unwrap();
        fs::write(root.join("book").join("foto.png"), "png").unwrap();
        assert!(is_book(&root));
        let mut files = Vec::new();
        list(&root, &root, &mut files);
        assert_eq!(files, ["book/día.md"]);
        let html = page(&root, &files);
        assert!(html.contains(r##"const texts = {"book/día.md":"# hola \u003c/script>\u003cscript>x()\u003c/script>"};"##));
        assert!(!html.contains("secreto"));
        fs::remove_dir_all(root.parent().unwrap()).ok();
    }
}
