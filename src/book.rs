// jotah book: busca la carpeta jotahbook en esta máquina, la sirve en http://localhost y abre google chrome en ella
// jotahbook es privado y solo está en la máquina de jotah: si no aparece, se dice en consola y no se abre nada
// dónde busca: la variable JOTAHBOOK, la carpeta actual o una de sus padres si se llama jotahbook,
// y jotahbook dentro de la carpeta actual, su padre y las carpetas habituales de proyectos del usuario
// solo escucha en 127.0.0.1, solo responde a localhost y no sirve archivos ocultos (.git, .env) ni llaves
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

const PAGE: &str = include_str!("book.html");
const NAME: &str = "jotahbook";
const ENV: &str = "JOTAHBOOK";
// el puerto de siempre, para que la pestaña y el historial de chrome sirvan entre una vez y otra
const PORT: u16 = 4848;
// lo que responde /__jotah, para reconocer un jotah book que ya está corriendo en el puerto
const SIGNATURE: &str = "jotah book";
const PROJECT_DIRS: [&str; 12] = [
    "Projects", "projects", "Proyectos", "proyectos", "dev", "code", "repos", "src", "Documents/GitHub", "Documents/Projects", "source/repos", "Desktop",
];
const BLOCKED_EXTENSIONS: [&str; 4] = ["pem", "key", "p12", "pfx"];

// la url del book que ya sirve este jotah (en el prompt, el servidor sigue mientras jotah esté abierto)
static SERVING: OnceLock<String> = OnceLock::new();

fn is_book(dir: &Path) -> bool {
    dir.is_dir() && dir.join("book").is_dir()
}

fn named_book(dir: &Path) -> bool {
    dir.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(NAME))
}

// las carpetas donde puede estar jotahbook, en orden; sin repetir
fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        list.extend(cwd.ancestors().filter(|dir| named_book(dir)).map(Path::to_path_buf));
        list.push(cwd.join(NAME));
        if let Some(parent) = cwd.parent() {
            list.push(parent.join(NAME));
        }
    }
    let home = crate::home();
    if !home.as_os_str().is_empty() {
        list.extend(PROJECT_DIRS.iter().map(|dir| home.join(dir).join(NAME)));
        list.push(home.join(NAME));
    }
    let mut seen = Vec::new();
    list.retain(|dir| {
        let key = dir.to_string_lossy().to_lowercase();
        if seen.contains(&key) { false } else { seen.push(key); true }
    });
    list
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
    Ok(candidates().into_iter().find(|dir| is_book(dir)))
}

pub fn book() -> io::Result<i32> {
    if let Some(url) = SERVING.get() {
        println!("el book ya está abierto en {url}");
        open_chrome(url);
        return Ok(0);
    }
    let found = match find() {
        Ok(Some(dir)) => dir,
        Ok(None) => {
            return Ok(crate::fail(&format!(
                "la carpeta {NAME} no está en esta computadora; si la tienes en otro lado, pon su ruta en la variable {ENV}"
            )))
        }
        Err(reason) => return Ok(crate::fail(&reason)),
    };
    let root = fs::canonicalize(&found)?;
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(listener) => listener,
        Err(_) if already_running(PORT) => {
            let url = format!("http://localhost:{PORT}/");
            println!("el book ya estaba abierto en {url}");
            open_chrome(&url);
            return Ok(0);
        }
        Err(_) => TcpListener::bind(("127.0.0.1", 0))?,
    };
    let port = listener.local_addr()?.port();
    let url = format!("http://localhost:{port}/");
    let server = {
        let root = root.clone();
        thread::spawn(move || serve(listener, root, port))
    };
    println!("{} en {url}", found.display());
    open_chrome(&url);
    if crate::IN_PROMPT.get().is_some() {
        // en el prompt el servidor queda corriendo y se vuelve al >; se cierra al salir de jotah
        SERVING.set(url).ok();
        println!("queda abierto mientras jotah siga abierto");
        return Ok(0);
    }
    if io::stdin().is_terminal() {
        println!("enter para cerrarlo");
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line).ok();
    } else {
        server.join().ok();
    }
    Ok(0)
}

fn already_running(port: u16) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)) else { return false };
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok();
    if write!(stream, "GET /__jotah HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n").is_err() {
        return false;
    }
    let mut response = String::new();
    stream.read_to_string(&mut response).ok();
    response.starts_with("HTTP/1.1 200") && response.ends_with(SIGNATURE)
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

fn serve(listener: TcpListener, root: PathBuf, port: u16) {
    let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    for stream in listener.incoming().flatten() {
        let root = root.clone();
        let hosts = hosts.clone();
        thread::spawn(move || {
            stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
            handle(stream, &root, &hosts).ok();
        });
    }
}

struct Response {
    status: &'static str,
    kind: &'static str,
    body: Vec<u8>,
}

fn text(status: &'static str, body: &str) -> Response {
    Response { status, kind: "text/plain; charset=utf-8", body: body.as_bytes().to_vec() }
}

fn handle(stream: TcpStream, root: &Path, hosts: &[String]) -> io::Result<()> {
    let mut reader = BufReader::new(&stream);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut host = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("host") {
                host = value.trim().to_lowercase();
            }
        }
    }
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    let response = if method != "GET" && method != "HEAD" {
        text("405 Method Not Allowed", "solo GET")
    } else if !hosts.contains(&host) {
        // otro host (una página que apunta su dominio a 127.0.0.1) no puede leer el book
        text("403 Forbidden", "solo desde localhost")
    } else {
        route(root, target.split(['?', '#']).next().unwrap_or("/"))
    };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        response.status,
        response.kind,
        response.body.len()
    )?;
    if method == "GET" {
        stream.write_all(&response.body)?;
    }
    stream.flush()
}

fn route(root: &Path, path: &str) -> Response {
    match path {
        "/" => Response { status: "200 OK", kind: "text/html; charset=utf-8", body: PAGE.as_bytes().to_vec() },
        "/__jotah" => text("200 OK", SIGNATURE),
        "/__jotah/files" => {
            let mut files = Vec::new();
            list(root, root, &mut files);
            files.sort();
            let items: Vec<String> = files.iter().map(|file| json_string(file)).collect();
            Response { status: "200 OK", kind: "application/json; charset=utf-8", body: format!("[{}]", items.join(",")).into_bytes() }
        }
        _ => file(root, path),
    }
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules" || name == "target"
}

fn blocked(name: &str) -> bool {
    hidden(name) || Path::new(name).extension().is_some_and(|ext| BLOCKED_EXTENSIONS.iter().any(|b| ext.eq_ignore_ascii_case(b)))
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

fn file(root: &Path, path: &str) -> Response {
    let Some(decoded) = percent_decode(path) else { return text("400 Bad Request", "ruta inválida") };
    let mut full = root.to_path_buf();
    for segment in decoded.split('/').filter(|s| !s.is_empty()) {
        let mut components = Path::new(segment).components();
        let plain = matches!((components.next(), components.next()), (Some(Component::Normal(_)), None));
        if !plain || segment.contains('\\') || segment.contains(':') || blocked(segment) {
            return text("404 Not Found", "no existe");
        }
        full.push(segment);
    }
    // por si un enlace dentro del book apunta afuera
    match fs::canonicalize(&full) {
        Ok(real) if real.starts_with(root) && real.is_file() => match fs::read(&real) {
            Ok(body) => Response { status: "200 OK", kind: content_type(&real), body },
            Err(_) => text("500 Internal Server Error", "no pude leerlo"),
        },
        _ => text("404 Not Found", "no existe"),
    }
}

fn content_type(path: &Path) -> &'static str {
    let ext = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        // nada que el navegador ejecute: html, svg y js del book se ven como texto
        _ => "text/plain; charset=utf-8",
    }
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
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
    fn decodes_paths() {
        assert_eq!(percent_decode("/book/d%C3%ADa.md").as_deref(), Some("/book/día.md"));
        assert_eq!(percent_decode("/a%2"), None);
        assert_eq!(percent_decode("/a%00"), None);
    }

    #[test]
    fn blocks_hidden_and_keys() {
        assert!(blocked(".git"));
        assert!(blocked(".env"));
        assert!(blocked("id.PEM"));
        assert!(!blocked("oct-23-2026.md"));
    }

    #[test]
    fn serves_only_inside_the_book() {
        let base = env::temp_dir().join(format!("jotah-book-test-{}", std::process::id()));
        let root = base.join(NAME);
        fs::create_dir_all(root.join("book")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("book").join("día.md"), "# hola").unwrap();
        fs::write(root.join(".git").join("config"), "secreto").unwrap();
        fs::write(base.join("afuera.md"), "afuera").unwrap();
        let root = fs::canonicalize(&root).unwrap();
        assert!(is_book(&root));
        assert_eq!(file(&root, "/book/d%C3%ADa.md").body, b"# hola");
        assert!(file(&root, "/.git/config").status.starts_with("404"));
        assert!(file(&root, "/../afuera.md").status.starts_with("404"));
        assert!(file(&root, "/book/..%2F..%2Fafuera.md").status.starts_with("404"));
        assert!(file(&root, "/book/..%5C..%5Cafuera.md").status.starts_with("404"));
        let listed = route(&root, "/__jotah/files").body;
        assert_eq!(String::from_utf8(listed).unwrap(), "[\"book/día.md\"]");
        fs::remove_dir_all(&base).ok();
    }
}
