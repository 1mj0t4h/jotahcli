// la contraseña de afk: nunca está en el código, la pone cada máquina con jotah pass
// se guarda solo su hash (pbkdf2-sha256 con sal aleatoria) en %LOCALAPPDATA%\jotahcli\pass.json en windows, o ~/.config/jotahcli/pass.json en macos y linux
// afk.ps1 lee ese archivo y compara con el mismo cálculo; para olvidar la contraseña basta con borrar el archivo
use crate::crypto::{base64_decode, base64_encode, pbkdf2_sha256, same};
use crate::sys;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

const ITERATIONS: u32 = 210_000;
const KEY_LENGTH: usize = 32;

pub fn data_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| crate::home().join("AppData").join("Local"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| crate::home().join(".config"))
    };
    base.join("jotahcli")
}

pub fn pass_file() -> PathBuf {
    data_dir().join("pass.json")
}

pub struct Record {
    iterations: u32,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

// lee "clave": "texto" o "clave": 123 de un json plano como el que escribe save
pub fn json_field(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(body) = rest.strip_prefix('"') {
        let mut value = String::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(value),
                '\\' => value.push(chars.next()?),
                _ => value.push(c),
            }
        }
        None
    } else {
        Some(rest.chars().take_while(|c| c.is_ascii_digit()).collect())
    }
}

pub fn read_record() -> Option<Record> {
    let text = fs::read_to_string(pass_file()).ok()?;
    if json_field(&text, "algorithm")? != "pbkdf2-sha256" {
        return None;
    }
    let iterations: u32 = json_field(&text, "iterations")?.parse().ok().filter(|&n| n > 0)?;
    let salt = base64_decode(&json_field(&text, "salt")?)?;
    let hash = base64_decode(&json_field(&text, "hash")?)?;
    if salt.is_empty() || hash.is_empty() {
        return None;
    }
    Some(Record { iterations, salt, hash })
}

fn matches(password: &str, record: &Record) -> bool {
    same(&pbkdf2_sha256(password.as_bytes(), &record.salt, record.iterations, record.hash.len()), &record.hash)
}

fn save(password: &str) -> io::Result<PathBuf> {
    let mut salt = [0u8; 16];
    sys::random(&mut salt)?;
    let hash = pbkdf2_sha256(password.as_bytes(), &salt, ITERATIONS, KEY_LENGTH);
    let text = format!(
        "{{\n  \"algorithm\": \"pbkdf2-sha256\",\n  \"iterations\": {ITERATIONS},\n  \"salt\": \"{}\",\n  \"hash\": \"{}\"\n}}",
        base64_encode(&salt),
        base64_encode(&hash)
    );
    let file = pass_file();
    fs::create_dir_all(data_dir())?;
    fs::write(&file, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

fn ask(label: &str) -> io::Result<Option<String>> {
    print!("{label}");
    io::stdout().flush()?;
    sys::read_hidden()
}

fn cancelled() -> i32 {
    println!("cancelado; no se cambió nada");
    1
}

// jotah pass: si ya hay una, pide la actual; después la nueva dos veces (lo que se escribe no se ve)
pub fn set_pass() -> io::Result<i32> {
    if let Some(current) = read_record() {
        let Some(old) = ask("contraseña actual: ")? else { return Ok(cancelled()) };
        if !matches(&old, &current) {
            eprintln!("no es la contraseña actual (si la olvidaste, borra {} y corre pass de nuevo)", pass_file().display());
            return Ok(1);
        }
    }
    let Some(first) = ask("nueva contraseña: ")? else { return Ok(cancelled()) };
    if first.is_empty() {
        eprintln!("la contraseña no puede estar vacía");
        return Ok(1);
    }
    let Some(second) = ask("repítela: ")? else { return Ok(cancelled()) };
    if first != second {
        eprintln!("no coinciden; no se cambió nada");
        return Ok(1);
    }
    let file = save(&first)?;
    println!("listo: contraseña guardada (solo su hash) en {}", file.display());
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // un pass.json escrito por el jotah de node, con la contraseña "nueva"
    #[test]
    fn reads_node_record() {
        let text = "{\n  \"algorithm\": \"pbkdf2-sha256\",\n  \"iterations\": 3,\n  \"salt\": \"c2FsdA==\",\n  \"hash\": \"AAA=\"\n}";
        assert_eq!(json_field(text, "salt").unwrap(), "c2FsdA==");
        assert_eq!(json_field(text, "iterations").unwrap(), "3");
        let record = Record { iterations: 1, salt: b"salt".to_vec(), hash: pbkdf2_sha256(b"password", b"salt", 1, 32) };
        assert!(matches("password", &record));
        assert!(!matches("Password", &record));
    }
}
