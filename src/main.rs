// jotah: mi cli; abre un prompt (>) donde cada línea es un comando de jotah, con o sin la palabra jotah delante (afk o jotah afk)
// jotah <comando> corre uno y sale, desde cualquier terminal, como npm o ng (jotah version, jotah pass)
// comandos: afk (bloquea la pantalla hasta la contraseña), book (abre en chrome el viewer de la carpeta jotahbook de esta máquina, en localhost:8080), pass (pide la contraseña de afk y guarda su hash en esta máquina), update (baja e instala el último jotah de las releases de github) y version (la versión de jotah)
// code (jotah en modo claude code: cuentas, consumo y carpetas), codex, claude y gemini (abren esa herramienta en la carpeta actual), login y logout <herramienta>
// los errores se muestran en rojo con una X y el porqué
// en el prompt también: clear y exit (o /bye); ctrl+c no cierra jotah
// jotah --install lo copia a una carpeta del path y jotah --uninstall lo quita
mod ai;
mod book;
mod code;
mod crypto;
mod install;
mod json;
mod local;
mod pass;
mod sys;
mod term;
mod update;

use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::OnceLock;

#[cfg(windows)]
const AFK_SCRIPT: &str = include_str!("afk.ps1");
// "jotah cli" en letras grandes y huecas, el mismo estilo del 1mj0t4h
const BANNER: [&str; 6] = [
    "   _           _              _                 _   _",
    "  (_)  _____  | |_    _____  | |___      ____  | | (_)",
    "  | | /  _  \\ |  _|  /  _  | |  _  \\    /  __| | | | |",
    "  | | | |_| | | |_   | |_| | | | | |    | |__  | | | |",
    " _/ | \\_____/  \\__|  \\___,_| |_| |_|    \\____| |_| |_|",
    "|__/",
];
// se marca al abrir el prompt: ahí jotah update avisa que hay que volver a abrir jotah
pub static IN_PROMPT: OnceLock<()> = OnceLock::new();
pub const EXIT: [&str; 6] = ["exit", "quit", "salir", "q", "/bye", "/exit"];

pub fn home() -> PathBuf {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

fn green(text: &str) -> String {
    if io::stdout().is_terminal() { format!("\x1b[32m{text}\x1b[0m") } else { text.to_string() }
}

// un error: una X y el porqué, en rojo; devuelve el código de salida 1
pub fn fail(reason: &str) -> i32 {
    let text = format!("X {reason}");
    if io::stderr().is_terminal() {
        eprintln!("\x1b[31m{text}\x1b[0m");
    } else {
        eprintln!("{text}");
    }
    1
}

// afk.ps1 va dentro del exe; se escribe junto a pass.json (solo si cambió) y lo corre powershell
fn afk(args: &[String]) -> io::Result<i32> {
    #[cfg(target_os = "macos")]
    { return mac_afk(args); }
    #[cfg(not(any(windows, target_os = "macos")))]
    { return Ok(fail("afk solo funciona en windows y macos")); }
    #[cfg(windows)]
    {
    if pass::read_record().is_none() {
        return Ok(fail("todavía no hay contraseña: corre jotah pass primero"));
    }
    let script = pass::data_dir().join("afk.ps1");
    // con bom, para que windows powershell lo lea como utf-8
    let content = format!("\u{feff}{}", AFK_SCRIPT.trim_start_matches('\u{feff}'));
    if fs::read_to_string(&script).ok().as_deref() != Some(content.as_str()) {
        fs::create_dir_all(pass::data_dir())?;
        fs::write(&script, &content)?;
    }
    let status = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-PassFile")
        .arg(pass::pass_file())
        .args(args)
        .status()?;
    match status.code() {
        Some(0) => Ok(0),
        Some(code) => Ok(fail(&format!("afk terminó con código {code}"))),
        None => Ok(fail("afk se cortó")),
    }
    }
}

// el ejecutable gráfico va dentro de jotah para que macos no necesite swift instalado
#[cfg(target_os = "macos")]
fn mac_afk(args: &[String]) -> io::Result<i32> {
    use std::os::unix::fs::PermissionsExt;
    if !args.is_empty() { return Ok(fail("afk en macos no acepta parámetros")); }
    if pass::read_record().is_none() {
        return Ok(fail("todavía no hay contraseña: corre jotah pass primero"));
    }
    let directory = std::env::temp_dir().join(format!("jotah-afk-{}", std::process::id()));
    fs::create_dir(&directory)?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    let helper = directory.join("afk");
    let result = (|| -> io::Result<i32> {
        fs::write(&helper, include_bytes!(concat!(env!("OUT_DIR"), "/jotah-afk")))?;
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700))?;
        println!("afk empieza en 3 s: deja a la vista lo que quieres ver de fondo");
        std::thread::sleep(std::time::Duration::from_secs(3));
        let status = Command::new(&helper).arg("--run").arg(pass::pass_file()).status()?;
        Ok(if status.success() { 0 } else { fail("afk no pudo iniciarse") })
    })();
    fs::remove_dir_all(&directory).ok();
    result
}

// jotah version: solo la versión de jotah
fn version() -> i32 {
    match update::BUILD {
        Some(build) => println!("jotah {} (build {build})", env!("CARGO_PKG_VERSION")),
        None => println!("jotah {}", env!("CARGO_PKG_VERSION")),
    }
    0
}

pub fn execute(mut tokens: Vec<String>) -> i32 {
    if tokens.first().is_some_and(|t| t.eq_ignore_ascii_case("jotah")) {
        tokens.remove(0);
    }
    let Some(name) = tokens.first() else { return 0 };
    let result = match name.to_lowercase().as_str() {
        "afk" => afk(&tokens[1..]),
        "book" => book::book(),
        "pass" => pass::set_pass(),
        "update" => update::update(),
        "code" => code::code(&tokens[1..]),
        "login" => ai::login(&tokens[1..]),
        "logout" => ai::logout(&tokens[1..]),
        "codex" | "claude" | "gemini" => match (ai::Tool::from(name), env::current_dir()) {
            (Some(tool), Ok(dir)) => ai::launch(tool, &tokens[1..], &dir),
            (_, Err(error)) => Err(error),
            (None, _) => Ok(0),
        },
        "clear" | "cls" => {
            print!("\x1b[2J\x1b[3J\x1b[H");
            io::stdout().flush().ok();
            Ok(0)
        }
        "version" | "--version" | "-v" => Ok(version()),
        _ => Ok(fail(&format!("{name} no es un comando de jotah"))),
    };
    result.unwrap_or_else(|error| fail(&error.to_string()))
}

// separa por espacios; lo que va entre comillas queda junto: codex exec "arregla el test"
// una comilla solo agrupa si se cierra más adelante, y la simple solo al principio de una palabra: así don't o it's quedan como están
pub fn tokenize(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    for (index, &c) in chars.iter().enumerate() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => current.push(c),
            None if (c == '"' || (c == '\'' && !started)) && chars[index + 1..].contains(&c) => {
                quote = Some(c);
                started = true;
            }
            None if c.is_whitespace() => {
                if started {
                    tokens.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            None => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        tokens.push(current);
    }
    tokens
}

fn repl() {
    IN_PROMPT.set(()).ok();
    let interactive = io::stdin().is_terminal();
    if interactive {
        println!("{}\n", green(&BANNER.join("\n")));
    }
    let stdin = io::stdin();
    loop {
        if interactive {
            print!("{} ", green(">"));
            io::stdout().flush().ok();
        }
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if EXIT.contains(&trimmed.to_lowercase().as_str()) {
            break;
        }
        execute(tokenize(trimmed));
    }
}

fn main() -> ExitCode {
    sys::setup_console();
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("--install") => install::install().unwrap_or_else(|error| fail(&error.to_string())),
        Some("--uninstall") => install::uninstall().unwrap_or_else(|error| fail(&error.to_string())),
        Some(_) => execute(args),
        None => {
            repl();
            0
        }
    };
    // un código que no entra en 0..255 (en windows, un programa que se cayó da uno negativo) sale como error, no como éxito
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

// una carpeta temporal para las pruebas, que se borra al terminar aunque falle un assert
#[cfg(test)]
pub struct TempDir(PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new(name: &str) -> TempDir {
        let path = env::temp_dir().join(format!("jotah-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}

#[cfg(test)]
impl std::ops::Deref for TempDir {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::tokenize;

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(tokenize("codex exec \"arregla el test\""), vec!["codex", "exec", "arregla el test"]);
        assert_eq!(tokenize("claude -p 'hola mundo'"), vec!["claude", "-p", "hola mundo"]);
        assert_eq!(tokenize("--prompt=\"a b\""), vec!["--prompt=a b"]);
        assert_eq!(tokenize("codex exec don't stop"), vec!["codex", "exec", "don't", "stop"]);
        assert_eq!(tokenize("it's Bob's"), vec!["it's", "Bob's"]);
        assert_eq!(tokenize("\"sin cerrar"), vec!["\"sin", "cerrar"]);
        assert_eq!(tokenize("\"don't\""), vec!["don't"]);
        assert_eq!(tokenize("  "), Vec::<String>::new());
    }
}
