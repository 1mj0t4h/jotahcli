// jotah: mi cli; abre un prompt (>) donde cada línea es un comando de jotah, con o sin la palabra jotah delante (afk o jotah afk)
// jotah <comando> corre uno y sale
// comandos: afk (bloquea la pantalla hasta la contraseña, windows) y pass (pide la contraseña de afk y guarda su hash en esta máquina)
// en el prompt también: clear y exit (o /bye); ctrl+c no cierra jotah
// jotah --install lo copia a una carpeta del path y jotah --uninstall lo quita
mod crypto;
mod install;
mod pass;
mod sys;

use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const AFK_SCRIPT: &str = include_str!("afk.ps1");
const EXIT: [&str; 6] = ["exit", "quit", "salir", "q", "/bye", "/exit"];

pub fn home() -> PathBuf {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

fn green(text: &str) -> String {
    if io::stdout().is_terminal() { format!("\x1b[32m{text}\x1b[0m") } else { text.to_string() }
}

fn dim(text: &str) -> String {
    if io::stdout().is_terminal() { format!("\x1b[2m{text}\x1b[0m") } else { text.to_string() }
}

// afk.ps1 va dentro del exe; se escribe junto a pass.json (solo si cambió) y lo corre powershell
fn afk(args: &[String]) -> io::Result<i32> {
    if !cfg!(windows) {
        eprintln!("afk solo funciona en windows");
        return Ok(1);
    }
    if pass::read_record().is_none() {
        eprintln!("todavía no hay contraseña: corre jotah pass primero");
        return Ok(1);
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
    Ok(status.code().unwrap_or(1))
}

fn execute(mut tokens: Vec<String>) -> i32 {
    if tokens.first().is_some_and(|t| t.eq_ignore_ascii_case("jotah")) {
        tokens.remove(0);
    }
    let Some(name) = tokens.first() else { return 0 };
    let result = match name.to_lowercase().as_str() {
        "afk" => afk(&tokens[1..]),
        "pass" => pass::set_pass(),
        "clear" | "cls" => {
            print!("\x1b[2J\x1b[3J\x1b[H");
            io::stdout().flush().ok();
            Ok(0)
        }
        _ => {
            eprintln!("{name} no es un comando de jotah");
            Ok(1)
        }
    };
    result.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    })
}

fn tokenize(line: &str) -> Vec<String> {
    line.split_whitespace().map(String::from).collect()
}

fn repl() {
    let interactive = io::stdin().is_terminal();
    if interactive {
        println!("{}\n", green("Jotah CLI"));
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
        let code = execute(tokenize(trimmed));
        if code != 0 {
            println!("{}", dim(&format!("(salió con código {code})")));
        }
    }
}

fn main() -> ExitCode {
    sys::setup_console();
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("--install") => install::install().unwrap_or_else(|error| {
            eprintln!("{error}");
            1
        }),
        Some("--uninstall") => install::uninstall().unwrap_or_else(|error| {
            eprintln!("{error}");
            1
        }),
        Some("--version") => {
            println!("jotah {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some(_) => execute(args),
        None => {
            repl();
            0
        }
    };
    ExitCode::from(code.clamp(0, 255) as u8)
}
