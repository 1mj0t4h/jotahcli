// jotah book: busca la carpeta jotahbook en esta máquina y abre en google chrome su viewer (jotahbook/viewer), el de siempre
// corre node viewer/preview.mjs desde jotahbook, que arma dist/ y lo sirve en http://localhost:8080 (la misma dirección de antes,
// así el navegador conserva lo que guarda la página: pines, tareas, bloc de notas, canciones); ctrl+c lo cierra
// jotahbook es privado y solo está en la máquina de jotah: si no aparece, se dice en consola y no se abre nada
// dónde busca: la variable JOTAHBOOK, la carpeta actual o una de sus padres si se llama jotahbook,
// y jotahbook dentro de la carpeta actual, su padre y las carpetas habituales de proyectos del usuario
use std::env;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const NAME: &str = "jotahbook";
const ENV: &str = "JOTAHBOOK";
const PREVIEW: &str = "viewer/preview.mjs";
const PORT: u16 = 8080;
const URL: &str = "http://localhost:8080/";

fn is_book(dir: &Path) -> bool {
    dir.is_dir() && dir.join("book").is_dir()
}

// Ok(Some) la encontró; Ok(None) no está; Err si JOTAHBOOK apunta a una carpeta que no sirve
pub fn find() -> Result<Option<PathBuf>, String> {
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
    if !root.join(PREVIEW).is_file() {
        return Ok(crate::fail(&format!("{} no tiene {PREVIEW}; actualiza {NAME} con git pull", root.display())));
    }
    if serving() {
        println!("el book ya estaba abierto en {URL}");
        open_chrome(URL);
        return Ok(0);
    }
    let mut command = Command::new("node");
    command.arg(PREVIEW).current_dir(&root).env("NO_OPEN", "1").env("PORT", PORT.to_string());
    crate::sys::ctrl_c_for(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(crate::fail("jotah book necesita node.js para el viewer: https://nodejs.org"))
        }
        Err(error) => return Err(error),
    };
    // espera a que el preview conteste (arma dist/ antes de escuchar) y recién ahí abre chrome
    let start = Instant::now();
    while !serving() {
        if child.try_wait()?.is_some() || start.elapsed() > Duration::from_secs(30) {
            child.kill().ok();
            return Ok(crate::fail(&format!("el viewer no arrancó; prueba npm run local en {}", root.display())));
        }
        thread::sleep(Duration::from_millis(200));
    }
    open_chrome(URL);
    child.wait()?;
    Ok(0)
}

// ¿hay un preview de jotahbook contestando en el puerto?
fn serving() -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&([127, 0, 0, 1], PORT).into(), Duration::from_millis(300)) else { return false };
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    if write!(stream, "HEAD /core/index.json HTTP/1.1\r\nHost: localhost:{PORT}\r\nConnection: close\r\n\r\n").is_err() {
        return false;
    }
    let mut response = String::new();
    stream.read_to_string(&mut response).ok();
    response.starts_with("HTTP/1.1 200")
}

// google chrome si está; si no, el navegador por defecto
fn open_chrome(url: &str) {
    let opened = if cfg!(windows) {
        let dirs = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];
        let chrome = dirs
            .iter()
            .filter_map(env::var_os)
            .map(|dir| PathBuf::from(dir).join(r"Google\Chrome\Application\chrome.exe"))
            .find(|path| path.is_file());
        match chrome {
            Some(chrome) => spawn(Command::new(chrome).arg(url)),
            None => false,
        }
    } else if cfg!(target_os = "macos") {
        run(Command::new("open").args(["-a", "Google Chrome", url]))
    } else {
        ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"].iter().any(|chrome| spawn(Command::new(chrome).arg(url)))
    };
    if opened {
        return;
    }
    println!("no encontré google chrome; lo abro en el navegador por defecto");
    let fallback = if cfg!(windows) {
        run(Command::new("cmd").args(["/C", "start", "", url]))
    } else if cfg!(target_os = "macos") {
        run(Command::new("open").arg(url))
    } else {
        spawn(Command::new("xdg-open").arg(url))
    };
    if !fallback {
        println!("ábrelo a mano: {url}");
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
