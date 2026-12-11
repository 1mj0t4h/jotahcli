// jotah code: jotah en modo claude code, a pantalla completa en la terminal
// arriba, las cuentas de codex, claude y gemini (sesión, plan y consumo); al medio, las carpetas para moverse con flechas y enter;
// abajo, una línea para escribir: claude, codex o gemini abren esa herramienta en la carpeta donde estás y, al salir, se vuelve acá
// también: login y logout <herramienta>, cd <carpeta>, los otros comandos de jotah, ? (ayuda) y esc o exit para salir
use crate::ai::{self, Account, Session, Tool};
use crate::term::{self, Key};
use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

const GREEN: &str = "\x1b[32m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RED: &str = "\x1b[31m";
const YELLOW: &str = "\x1b[33m";
const RESET: &str = "\x1b[0m";
// cada cuánto se vuelven a leer las cuentas solas
const REFRESH: Duration = Duration::from_secs(300);
const READING: &str = "leyendo las cuentas…";
// los comandos de jotah que se corren fuera de la pantalla y vuelven con enter
const JOTAH: [&str; 7] = ["login", "logout", "book", "update", "version", "pass", "afk"];
const HELP: [(&str, &str); 11] = [
    ("↑ ↓  pgup pgdn", "elige una carpeta"),
    ("enter", "entra a la carpeta elegida, o corre lo que escribiste"),
    ("← →", "sube a la carpeta de arriba / entra a la elegida"),
    ("escribir", "elige la carpeta que empieza así (o que lo tiene, desde 3 letras)"),
    ("claude, codex, gemini", "abre esa herramienta en esta carpeta (lo que sigue se le pasa tal cual)"),
    ("login, logout <una>", "entra o sale de tu cuenta de codex, claude o gemini"),
    ("cd <carpeta>", "va a esa carpeta (también ~, .. o una ruta)"),
    ("book, update, version", "los demás comandos de jotah"),
    ("ctrl+r", "vuelve a leer las cuentas"),
    ("esc", "borra lo escrito; si no hay nada, sale"),
    ("exit", "sale de jotah code"),
];

enum Action {
    None,
    Quit,
    Tool(Tool, Vec<String>),
    Jotah(Vec<String>),
}

struct Screen {
    dir: PathBuf,
    entries: Vec<String>,
    // si hay carpeta de arriba, la fila 0 es ".."
    up: bool,
    selected: usize,
    scroll: usize,
    // cuántas carpetas entran en pantalla: lo que se mueven pgup y pgdn
    page: usize,
    input: Vec<char>,
    cursor: usize,
    // (es error, texto); se borra con la próxima tecla
    message: Option<(bool, String)>,
    help: bool,
    accounts: Option<Vec<Account>>,
    loading: Option<Receiver<Vec<Account>>>,
    loaded: Instant,
}

// caracteres que moverían el cursor o darían vuelta el texto (un nombre de carpeta con \n, \x1b o marcas de dirección): se ven como ?
fn unsafe_char(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

// columnas que ocupa un carácter: 0 los acentos sueltos (macos puede guardar á como a + ´) y 2 los anchos (chino, japonés, emojis)
fn char_width(c: char) -> usize {
    match c as u32 {
        0x0300..=0x036f | 0x0483..=0x0489 | 0x0591..=0x05bd | 0x0610..=0x061a | 0x064b..=0x065f | 0x0e31 | 0x0e34..=0x0e3a
        | 0x0e47..=0x0e4e | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x200b..=0x200d | 0x2060..=0x2064 | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0xfeff | 0xe0100..=0xe01ef => 0,
        0x1100..=0x115f | 0x231a..=0x231b | 0x23e9..=0x23ec | 0x23f0 | 0x23f3 | 0x25fd..=0x25fe | 0x2614..=0x2615
        | 0x2648..=0x2653 | 0x267f | 0x2693 | 0x26a1 | 0x26aa..=0x26ab | 0x26bd..=0x26be | 0x26c4..=0x26c5 | 0x26ce | 0x26d4
        | 0x26ea | 0x26f2..=0x26f3 | 0x26f5 | 0x26fa | 0x26fd | 0x2705 | 0x270a..=0x270b | 0x2728 | 0x274c | 0x274e
        | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27b0 | 0x27bf | 0x2b1b..=0x2b1c | 0x2b50 | 0x2b55
        | 0x2e80..=0x303e | 0x3041..=0x33ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xa000..=0xa4cf | 0xac00..=0xd7a3
        | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f000..=0x1faff | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn text_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

// lo que entra de text en room columnas (con … si se cortó) y cuánto ocupa
fn fit(text: &str, room: usize) -> (String, usize) {
    let chars: Vec<char> = text.chars().map(|c| if unsafe_char(c) { '?' } else { c }).collect();
    let total: usize = chars.iter().map(|&c| char_width(c)).sum();
    if total <= room {
        return (chars.into_iter().collect(), total);
    }
    if room == 0 {
        return (String::new(), 0);
    }
    let mut shown = String::new();
    let mut width = 0;
    for c in chars {
        let size = char_width(c);
        if width + size > room - 1 {
            break;
        }
        shown.push(c);
        width += size;
    }
    shown.push('…');
    (shown, width + 1)
}

// una línea de pantalla: texto con colores y su ancho visible, cortada al ancho que haya
struct Line {
    text: String,
    width: usize,
    max: usize,
}

impl Line {
    fn new(max: usize) -> Line {
        Line { text: String::new(), width: 0, max }
    }

    // una línea ya armada (los bordes de las cajas), de la que se sabe el ancho
    fn fixed(text: String, width: usize) -> Line {
        Line { text, width, max: width }
    }

    fn push(&mut self, text: &str, style: &str) -> &mut Line {
        let room = self.max.saturating_sub(self.width);
        if room == 0 || text.is_empty() {
            return self;
        }
        let (shown, width) = fit(text, room);
        self.width += width;
        if style.is_empty() {
            self.text.push_str(&shown);
        } else {
            self.text.push_str(style);
            self.text.push_str(&shown);
            self.text.push_str(RESET);
        }
        self
    }

    fn pad(&mut self, to: usize) -> &mut Line {
        let to = to.min(self.max);
        if self.width < to {
            self.text.push_str(&" ".repeat(to - self.width));
            self.width = to;
        }
        self
    }
}

fn home_relative(path: &Path) -> String {
    let home = crate::home();
    match path.strip_prefix(&home) {
        Ok(rest) if !home.as_os_str().is_empty() => {
            if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
            }
        }
        _ => path.display().to_string(),
    }
}

// quita los . y resuelve los .. sin tocar el disco
fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn expand(text: &str, base: &Path) -> PathBuf {
    let text = text.trim();
    let path = if text == "~" {
        crate::home()
    } else if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        crate::home().join(rest)
    } else {
        base.join(text)
    };
    clean(&path)
}

fn hidden(entry: &fs::DirEntry) -> bool {
    if entry.file_name().to_string_lossy().starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_HIDDEN y FILE_ATTRIBUTE_SYSTEM
        if entry.metadata().map(|meta| meta.file_attributes() & 0x6 != 0).unwrap_or(false) {
            return true;
        }
    }
    false
}

// el tipo viene con la lista, sin abrir cada archivo; un enlace se sigue para ver si lleva a una carpeta
fn is_folder(entry: &fs::DirEntry) -> bool {
    match entry.file_type() {
        Ok(kind) if kind.is_symlink() => entry.path().is_dir(),
        Ok(kind) => kind.is_dir(),
        Err(_) => entry.path().is_dir(),
    }
}

fn folders(dir: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(dir)?
        .flatten()
        .filter(|entry| !hidden(entry) && is_folder(entry))
        .take(5000)
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    Ok(names)
}

// si lo escrito elige esa carpeta: su principio, o una parte de 3 letras o más (así ls no elige tools)
fn fits(name: &str, text: &str) -> bool {
    let (name, text) = (name.to_lowercase(), text.to_lowercase());
    name.starts_with(&text) || (text.chars().count() >= 3 && name.contains(&text))
}

// text sin la palabra word al principio (jotah codex → codex), si empieza con ella
fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let head = text.get(..word.len())?;
    let rest = &text[word.len()..];
    (head.eq_ignore_ascii_case(word) && (rest.is_empty() || rest.starts_with(char::is_whitespace))).then(|| rest.trim_start())
}

fn unquote(text: &str) -> &str {
    let text = text.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return inner;
        }
    }
    text
}

fn percent_style(used: f64) -> &'static str {
    if used >= 80.0 {
        RED
    } else if used >= 50.0 {
        YELLOW
    } else {
        GREEN
    }
}

fn bar(used: f64, width: usize) -> String {
    let filled = ((used.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    format!("{}{}", "█".repeat(filled.min(width)), "░".repeat(width - filled.min(width)))
}

impl Screen {
    fn new(dir: PathBuf) -> Screen {
        let mut screen = Screen {
            dir: PathBuf::new(),
            entries: Vec::new(),
            up: false,
            selected: 0,
            scroll: 0,
            page: 1,
            input: Vec::new(),
            cursor: 0,
            message: None,
            help: false,
            accounts: None,
            loading: None,
            loaded: Instant::now(),
        };
        screen.open(dir, None);
        screen
    }

    fn rows(&self) -> usize {
        self.entries.len() + usize::from(self.up)
    }

    fn name(&self, row: usize) -> Option<&str> {
        match (self.up, row) {
            (true, 0) => Some(".."),
            (true, row) => self.entries.get(row - 1).map(String::as_str),
            (false, row) => self.entries.get(row).map(String::as_str),
        }
    }

    // entra a dir; si se viene de una carpeta de adentro, la deja elegida
    fn open(&mut self, dir: PathBuf, select: Option<String>) {
        match folders(&dir) {
            Ok(entries) => {
                self.up = dir.parent().is_some();
                self.dir = dir;
                self.entries = entries;
                let first = usize::from(self.up && !self.entries.is_empty());
                self.selected = select
                    .and_then(|name| self.entries.iter().position(|entry| *entry == name))
                    .map(|index| index + usize::from(self.up))
                    .unwrap_or(first);
                self.scroll = 0;
                self.help = false;
            }
            Err(error) => {
                self.message = Some((true, format!("no pude abrir {}: {error}", home_relative(&dir))));
                // la carpeta del principio se muestra igual, vacía, para poder subir desde ahí
                if self.dir.as_os_str().is_empty() {
                    self.up = dir.parent().is_some();
                    self.dir = dir;
                    self.entries.clear();
                    self.selected = 0;
                    self.scroll = 0;
                }
            }
        }
    }

    fn go_up(&mut self) {
        if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
            let from = self.dir.file_name().map(|name| name.to_string_lossy().to_string());
            self.open(parent, from);
        }
    }

    fn open_selected(&mut self) {
        match self.name(self.selected) {
            Some("..") if self.up && self.selected == 0 => self.go_up(),
            Some(name) => {
                let target = self.dir.join(name);
                self.open(target, None);
            }
            None => {}
        }
    }

    fn go(&mut self, target: &str) {
        let target = target.trim();
        if target.is_empty() {
            self.open(crate::home(), None);
            return;
        }
        let path = expand(target, &self.dir);
        if path.is_dir() {
            let from = if path == self.dir.parent().map(Path::to_path_buf).unwrap_or_default() {
                self.dir.file_name().map(|name| name.to_string_lossy().to_string())
            } else {
                None
            };
            self.open(path, from);
        } else {
            self.message = Some((true, format!("{target} no es una carpeta")));
        }
    }

    // force: después de usar una herramienta o con ctrl+r, aunque ya hubiera una lectura en curso (sería de antes)
    fn load_accounts(&mut self, force: bool) {
        if self.loading.is_some() && !force {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            sender.send(ai::accounts()).ok();
        });
        self.loading = Some(receiver);
        self.loaded = Instant::now();
    }

    fn poll(&mut self) {
        if let Some(receiver) = &self.loading {
            match receiver.try_recv() {
                Ok(accounts) => {
                    self.accounts = Some(accounts);
                    self.loading = None;
                    if self.message.as_ref().is_some_and(|(_, text)| text == READING) {
                        self.message = None;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.loading = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.loading.is_none() && self.loaded.elapsed() > REFRESH {
            self.load_accounts(false);
        }
    }

    fn text(&self) -> String {
        self.input.iter().collect()
    }

    // al escribir, queda elegida la primera carpeta que empieza así (o que lo tiene, desde 3 letras)
    fn type_ahead(&mut self) {
        let text = self.text().trim().to_lowercase();
        let word = text.split_whitespace().next().unwrap_or("");
        if text.is_empty() || is_command(word) {
            return;
        }
        let offset = usize::from(self.up);
        let found = self
            .entries
            .iter()
            .position(|name| name.to_lowercase().starts_with(&text))
            .or_else(|| self.entries.iter().position(|name| fits(name, &text)));
        if let Some(index) = found {
            self.selected = index + offset;
        }
    }

    // la carpeta elegida, si lo escrito la elige
    fn matching(&self, text: &str) -> Option<String> {
        let name = self.name(self.selected)?;
        (name != ".." && fits(name, text)).then(|| name.to_string())
    }

    fn move_selection(&mut self, delta: isize) {
        let rows = self.rows();
        if rows == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).clamp(0, rows as isize - 1) as usize;
    }

    fn handle(&mut self, key: Key) -> Action {
        if self.help && !matches!(key, Key::CtrlC | Key::CtrlD) {
            self.help = false;
            return Action::None;
        }
        self.message = None;
        let empty = self.input.is_empty();
        let page = self.page.max(1) as isize;
        match key {
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-page),
            Key::PageDown => self.move_selection(page),
            Key::Home if empty => self.selected = 0,
            Key::End if empty => self.selected = self.rows().saturating_sub(1),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.input.len(),
            Key::Left if empty => self.go_up(),
            Key::Right if empty => {
                if self.name(self.selected) != Some("..") {
                    self.open_selected();
                }
            }
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(self.input.len()),
            Key::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.input.remove(self.cursor);
                    self.type_ahead();
                }
            }
            Key::Delete => {
                if self.cursor < self.input.len() {
                    self.input.remove(self.cursor);
                    self.type_ahead();
                }
            }
            Key::CtrlU => {
                self.input.clear();
                self.cursor = 0;
            }
            Key::Esc | Key::CtrlC if !empty => {
                self.input.clear();
                self.cursor = 0;
            }
            Key::Esc | Key::CtrlC | Key::CtrlD if empty => return Action::Quit,
            Key::CtrlR => {
                self.load_accounts(true);
                self.message = Some((false, READING.into()));
            }
            Key::Char('?') if empty => self.help = true,
            Key::Char(c) if !c.is_control() => {
                self.input.insert(self.cursor, c);
                self.cursor += 1;
                self.type_ahead();
            }
            Key::Enter => return self.submit(),
            _ => {}
        }
        Action::None
    }

    fn submit(&mut self) -> Action {
        let text = self.text().trim().to_string();
        self.input.clear();
        self.cursor = 0;
        if text.is_empty() {
            self.open_selected();
            return Action::None;
        }
        // el nombre entero de una carpeta de acá con espacios (codex viejo, book de 2025) gana al comando con que empieza
        if text.contains(char::is_whitespace) {
            let lower = text.to_lowercase();
            if let Some(name) = self.entries.iter().find(|name| name.to_lowercase() == lower).cloned() {
                let target = self.dir.join(name);
                self.open(target, None);
                return Action::None;
            }
        }
        let rest = strip_word(&text, "jotah").unwrap_or(&text);
        let tokens = crate::tokenize(rest);
        let Some(first) = tokens.first().map(|token| token.to_lowercase()) else {
            // solo jotah: la ayuda dice qué se puede escribir
            self.help = true;
            return Action::None;
        };
        if let Some(tool) = Tool::from(&first) {
            return Action::Tool(tool, tokens[1..].to_vec());
        }
        if JOTAH.contains(&first.as_str()) {
            return Action::Jotah(tokens);
        }
        if crate::EXIT.contains(&first.as_str()) {
            return Action::Quit;
        }
        match first.as_str() {
            // cd usa el resto tal cual, sin separar por comillas: cd mi carpeta, cd "otra carpeta", cd l'atelier
            "cd" => self.go(unquote(strip_word(rest, "cd").unwrap_or(""))),
            ".." => self.go_up(),
            "~" => self.open(crate::home(), None),
            "?" | "ayuda" | "help" => self.help = true,
            "clear" | "cls" => {}
            "code" => self.message = Some((false, "ya estás en jotah code".into())),
            _ => {
                if let Some(name) = self.matching(rest) {
                    let target = self.dir.join(name);
                    self.open(target, None);
                } else if expand(rest, &self.dir).is_dir() {
                    self.go(rest);
                } else {
                    self.message = Some((true, format!("X {rest}: no es un comando de jotah ni una carpeta de acá (? para ver qué hay)")));
                }
            }
        }
        Action::None
    }

    // las filas de una herramienta: estado, cuenta y plan, y el consumo (en la misma fila o, si hay lugar, en la de abajo)
    fn account_lines(&self, tool: Tool, width: usize, who_width: usize, now: i64, two: bool) -> Vec<Line> {
        let account = self.accounts.as_ref().and_then(|accounts| accounts.iter().find(|account| account.tool == tool));
        let (dot, dot_style) = match account.map(|account| (account.installed, account.session)) {
            None | Some((false, _)) => ("○", DIM),
            Some((true, Session::Yes)) => ("●", GREEN),
            Some((true, Session::No)) => ("○", ""),
            Some((true, Session::Unknown)) => ("●", YELLOW),
        };
        let mut first = Line::new(width);
        let mut second = Line::new(width);
        second.push("          ", "");
        first.push(dot, dot_style).push(" ", "").push(&format!("{:<7}", tool.name()), BOLD).push(" ", "");
        let lines = |first: Line, second: Line| if two { vec![first, second] } else { vec![first] };
        let Some(account) = account else {
            first.push("leyendo…", DIM);
            return lines(first, second);
        };
        if !account.installed {
            first.push("no está instalado", DIM).push(&format!(" · login {} te dice cómo", tool.name()), DIM);
            return lines(first, second);
        }
        if account.session == Session::No {
            first.push("sin sesión", "").push(&format!(" · escribe login {}", tool.name()), DIM);
            return lines(first, second);
        }
        let start = first.width;
        let who = account.who.clone().unwrap_or_else(|| if account.session == Session::Yes { "con sesión".into() } else { "sesión sin confirmar".into() });
        first.push(&who, "");
        if let Some(plan) = &account.plan {
            first.push(" · ", DIM).push(plan, "");
        }
        if let Some(label) = account.label {
            first.push(&format!(" ({label})"), DIM);
        }
        let target = if two {
            &mut second
        } else {
            let column = (start + who_width + 2).max(first.width + 2);
            first.pad(column);
            &mut first
        };
        if account.windows.is_empty() {
            if let Some(note) = &account.note {
                target.push(note, DIM);
            }
        } else {
            let room = target.max.saturating_sub(target.width);
            for (text, style) in usage(account, now, room) {
                target.push(&text, style);
            }
        }
        // si el consumo no es de recién (claude lo guarda cuando se usa), se dice de cuándo es
        if let Some(fetched) = account.fetched.filter(|fetched| now - fetched > 600) {
            let text = format!("  datos de hace {}", ai::span(now - fetched));
            let line = &mut first;
            if line.max.saturating_sub(line.width) >= text_width(&text) {
                line.push(&text, DIM);
            }
        }
        lines(first, second)
    }

    // la pantalla entera, una línea por fila, y dónde va el cursor (fila y columna, desde 1)
    fn layout(&mut self, rows: usize, cols: usize) -> (Vec<Line>, usize, usize) {
        let (rows, cols) = (rows.max(1), cols.max(1));
        // tres tamaños: cuentas en dos filas cada una, en una fila, o todo sin cajas para terminales chicas
        let two = rows >= 26 && cols >= 60;
        let compact = !two && (rows < 17 || cols < 50);
        let inner = cols.saturating_sub(4);
        let now = ai::now();
        let who_width = self
            .accounts
            .as_ref()
            .and_then(|accounts| {
                accounts
                    .iter()
                    .filter(|account| account.installed && account.session != Session::No)
                    .map(|account| {
                        account.who.as_deref().map_or(10, text_width)
                            + account.plan.as_deref().map_or(0, |plan| text_width(plan) + 3)
                            + account.label.map_or(0, |label| text_width(label) + 3)
                    })
                    .max()
            })
            .unwrap_or(10)
            .min(inner / 3);
        let dir = home_relative(&self.dir);
        let build = crate::update::BUILD.map(|build| format!(" build {build} ")).unwrap_or_default();
        let boxed = |content: Line| -> Line {
            let mut content = content;
            content.pad(inner);
            Line::fixed(format!("{DIM}│{RESET} {} {DIM}│{RESET}", content.text), cols)
        };
        let border = |left: char, right: char| Line::fixed(format!("{DIM}{left}{}{right}{RESET}", "─".repeat(cols.saturating_sub(2))), cols);

        // arriba: título, carpeta y cuentas (con cajas, siempre hay al menos 50 columnas)
        let mut top: Vec<Line> = Vec::new();
        if compact {
            let mut title = Line::new(cols);
            title.push("jotah code", &format!("{GREEN}{BOLD}")).push("  ", "").push(&dir, BOLD);
            top.push(title);
            for tool in ai::TOOLS {
                top.extend(self.account_lines(tool, cols, who_width, now, false));
            }
        } else {
            let title = " jotah code ";
            let dashes = cols.saturating_sub(4 + title.len() + build.len());
            let width = 4 + title.len() + dashes + build.len();
            top.push(Line::fixed(format!("{DIM}╭─{RESET}{GREEN}{BOLD}{title}{RESET}{DIM}{}{build}─╮{RESET}", "─".repeat(dashes)), width));
            let mut path = Line::new(inner);
            path.push(&dir, BOLD);
            top.push(boxed(path));
            top.push(boxed(Line::new(inner)));
            for tool in ai::TOOLS {
                top.extend(self.account_lines(tool, inner, who_width, now, two).into_iter().map(boxed));
            }
            top.push(border('╰', '╯'));
            top.push(Line::new(cols));
        }

        // abajo: la línea para escribir y la ayuda corta (o el último mensaje)
        let field = if compact { cols } else { inner };
        let room = field.saturating_sub(2).max(1);
        let widths: Vec<usize> = self.input.iter().map(|&c| char_width(c)).collect();
        // lo escrito se corre a la izquierda para que el cursor quede a la vista (y libre la última columna, la del …)
        let mut start = 0;
        while start < self.cursor && widths[start..self.cursor].iter().sum::<usize>() > room.saturating_sub(2) {
            start += 1;
        }
        let mut input = Line::new(field);
        input.push("> ", GREEN);
        if self.input.is_empty() {
            input.push("escribe claude, codex o gemini para trabajar en esta carpeta · ? ayuda", DIM);
        } else {
            input.push(&self.input[start..].iter().collect::<String>(), "");
        }
        let offset = 2 + widths[start..self.cursor].iter().sum::<usize>();
        // la última fila no llega a la última columna: así ninguna terminal corre la pantalla al escribirla
        let mut hint = Line::new(cols.saturating_sub(1).max(1));
        match &self.message {
            Some((true, text)) => hint.push(&format!("  {text}"), RED),
            Some((false, text)) => hint.push(&format!("  {text}"), GREEN),
            None => hint.push("  ↑↓ elegir · enter entrar · ← volver · ? ayuda · esc salir", DIM),
        };
        let (mut bottom, input_index, input_column) = if compact {
            (vec![input, hint], 0, offset + 1)
        } else {
            (vec![Line::new(cols), border('╭', '╮'), boxed(input), border('╰', '╯'), hint], 2, offset + 3)
        };

        // cuántas filas quedan para las carpetas
        let mut top_rows = top.len();
        let list_rows = if rows > top.len() + bottom.len() {
            rows - top.len() - bottom.len()
        } else {
            // terminal muy chica (solo pasa sin cajas): primero la línea para escribir, después una carpeta,
            // la ayuda corta y lo de arriba que entre
            let mut budget = rows - 1;
            let list = budget.min(1);
            budget -= list;
            if budget == 0 {
                bottom.truncate(input_index + 1);
            } else {
                budget -= 1;
            }
            top_rows = budget.min(top.len());
            list + budget - top_rows
        };

        // al medio: las carpetas (o la ayuda)
        let mut middle: Vec<Line> = Vec::new();
        if self.help {
            for (keys, what) in HELP {
                let mut line = Line::new(cols);
                line.push("  ", "").push(&format!("{keys:<24}"), GREEN).push(what, "");
                middle.push(line);
            }
        } else if self.rows() == 0 {
            let mut line = Line::new(cols);
            line.push("  no hay carpetas acá", DIM);
            middle.push(line);
        } else {
            let total = self.rows();
            let capacity = if total > list_rows { list_rows.saturating_sub(1).max(1) } else { list_rows.max(1) };
            self.page = capacity;
            if self.selected < self.scroll {
                self.scroll = self.selected;
            } else if self.selected >= self.scroll + capacity {
                self.scroll = self.selected + 1 - capacity;
            }
            self.scroll = self.scroll.min(total.saturating_sub(capacity));
            for row in self.scroll..(self.scroll + capacity).min(total) {
                let name = self.name(row).unwrap_or("");
                let mut line = Line::new(cols);
                if row == self.selected {
                    line.push(" ❯ ", GREEN).push(name, &format!("{GREEN}{BOLD}"));
                } else if name == ".." && self.up && row == 0 {
                    line.push("   ", "").push(name, DIM);
                } else {
                    line.push("   ", "").push(name, "");
                }
                middle.push(line);
            }
            if total > capacity {
                let mut line = Line::new(cols);
                line.push(&format!("   {} de {}", self.selected + 1, total), DIM);
                middle.push(line);
            }
        }
        middle.truncate(list_rows);
        while middle.len() < list_rows {
            middle.push(Line::new(cols));
        }

        let mut lines: Vec<Line> = top.into_iter().take(top_rows).collect();
        lines.extend(middle);
        let cursor_row = lines.len() + input_index + 1;
        lines.extend(bottom);
        lines.truncate(rows);
        (lines, cursor_row.min(rows), input_column.clamp(1, cols))
    }

    // lo que se manda a la terminal: cada fila en su lugar (\x1b[fila;1H), y lo que sobra a la derecha se borra solo si la
    // fila no llegó al borde: borrar justo después de escribir la última columna se comería ese último carácter
    fn render(&mut self, rows: usize, cols: usize) -> String {
        let (lines, cursor_row, cursor_col) = self.layout(rows, cols);
        let mut frame = String::from("\x1b[?25l");
        for (index, line) in lines.iter().enumerate() {
            frame.push_str(&format!("\x1b[{};1H{}", index + 1, line.text));
            if line.width < cols {
                frame.push_str("\x1b[K");
            }
        }
        if lines.len() < rows {
            frame.push_str(&format!("\x1b[{};1H\x1b[J", lines.len() + 1));
        }
        frame.push_str(&format!("\x1b[{cursor_row};{cursor_col}H\x1b[?25h"));
        frame
    }
}

// el consumo, con el detalle que entre: barras y cuándo vuelve a cero, solo barras, o solo porcentajes
fn usage(account: &Account, now: i64, room: usize) -> Vec<(String, &'static str)> {
    let mut pieces: Vec<(String, &'static str)> = Vec::new();
    for level in [3, 2, 1] {
        pieces.clear();
        for (index, window) in account.windows.iter().enumerate() {
            // si ya pasó la hora en que vuelve a cero, lo guardado es de antes: ahora está en 0
            let reset = window.resets.filter(|resets| *resets > now);
            let used = if window.resets.is_some() && reset.is_none() { 0.0 } else { window.used };
            let style = percent_style(used);
            if index > 0 {
                pieces.push(("   ".into(), ""));
            }
            pieces.push((format!("{:<7}", window.label), DIM));
            if level >= 2 {
                pieces.push((format!("{} ", bar(used, 10)), style));
            }
            pieces.push((format!("{used:>3.0} %"), style));
            if level == 3 {
                let reset = reset.map(|resets| format!(" ↻ {}", ai::span(resets - now))).unwrap_or_default();
                pieces.push((format!("{reset:<14}"), DIM));
            }
        }
        if pieces.iter().map(|(text, _)| text_width(text)).sum::<usize>() <= room {
            break;
        }
    }
    pieces
}

// lo que corrió pudo dejar la terminal cambiada (modo crudo, sin eco, sin bloqueo): vuelve como estaba antes de jotah code
fn settle(original: Option<&term::Mode>) {
    if let Some(original) = original {
        original.restore();
    }
    term::blocking();
}

// sale de la pantalla de jotah code, corre algo con la terminal normal y vuelve; con wait, espera un enter antes de volver
fn outside<T>(raw: &mut Option<term::Raw>, original: Option<&term::Mode>, wait: bool, work: impl FnOnce() -> T) -> T {
    term::write(term::LEAVE_SCREEN);
    raw.take();
    let result = work();
    settle(original);
    if wait {
        pause();
    }
    *raw = term::Raw::enter();
    term::write(term::ENTER_SCREEN);
    result
}

static ORIGINAL: Mutex<Option<term::Mode>> = Mutex::new(None);
static HOOK: Once = Once::new();

// con panic = "abort" no corren los drop: si algo falla, este hook deja la terminal como estaba antes de cortar
fn guard(mode: Option<term::Mode>) {
    if let Ok(mut slot) = ORIGINAL.lock() {
        *slot = mode;
    }
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Ok(slot) = ORIGINAL.try_lock() {
                if let Some(mode) = slot.as_ref() {
                    term::write(term::LEAVE_SCREEN);
                    mode.restore();
                }
            }
            previous(info);
        }));
    });
}

fn pause() {
    print!("\n{DIM}enter para volver a jotah code{RESET}");
    io::Write::flush(&mut io::stdout()).ok();
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).ok();
}

// jotah code [carpeta]
pub fn code(args: &[String]) -> io::Result<i32> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(crate::fail("jotah code necesita una terminal"));
    }
    let here = env::current_dir()?;
    // una ruta con espacios puede venir sin comillas: se juntan las palabras
    let start = if args.is_empty() { here } else { expand(&args.join(" "), &here) };
    if !start.is_dir() {
        return Ok(crate::fail(&format!("{} no es una carpeta", start.display())));
    }
    let mut screen = Screen::new(start);
    screen.load_accounts(false);
    let original = term::Mode::save();
    let Some(first) = term::Raw::enter() else { return Ok(crate::fail("no pude poner la terminal en modo jotah code")) };
    guard(original.clone());
    let mut raw = Some(first);
    term::write(term::ENTER_SCREEN);
    let mut last = String::new();
    loop {
        screen.poll();
        let (rows, cols) = term::size();
        let frame = screen.render(rows, cols);
        if frame != last {
            term::write(&frame);
            last = frame;
        }
        let Some(terminal) = raw.as_mut() else { break };
        let mut action = Action::None;
        for key in terminal.keys() {
            action = screen.handle(key);
            if !matches!(action, Action::None) {
                break;
            }
        }
        match action {
            Action::None => {}
            Action::Quit => break,
            Action::Tool(tool, args) => {
                if ai::find(tool).is_none() {
                    screen.message = Some((true, format!("{} no está instalado; instálalo con: {}", tool.name(), tool.install())));
                    continue;
                }
                let dir = screen.dir.clone();
                // sin nada más se abre la herramienta y al salir se vuelve directo; con algo más (codex exec "...", --version)
                // lo que escriba queda a la vista hasta el enter
                let code = outside(&mut raw, original.as_ref(), !args.is_empty(), || ai::launch(tool, &args, &dir));
                match code {
                    Ok(0) | Ok(130) => {}
                    Ok(code) => screen.message = Some((true, format!("{} terminó con código {code}", tool.name()))),
                    Err(error) => screen.message = Some((true, format!("no pude abrir {}: {error}", tool.name()))),
                }
                screen.load_accounts(true);
                last.clear();
            }
            Action::Jotah(tokens) => {
                outside(&mut raw, original.as_ref(), true, || crate::execute(tokens));
                screen.load_accounts(true);
                last.clear();
            }
        }
    }
    term::write(term::LEAVE_SCREEN);
    drop(raw);
    settle(original.as_ref());
    guard(None);
    Ok(0)
}

fn is_command(word: &str) -> bool {
    Tool::from(word).is_some() || JOTAH.contains(&word) || crate::EXIT.contains(&word) || matches!(word, "cd" | ".." | "~" | "?" | "ayuda" | "help" | "clear" | "cls" | "code" | "jotah")
}

#[cfg(test)]
mod tests {
    use super::*;

    // el ancho de un texto sin sus secuencias de color
    fn visible_width(text: &str) -> usize {
        let mut width = 0;
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                width += char_width(c);
            }
        }
        width
    }

    #[test]
    fn cleans_paths() {
        assert_eq!(clean(Path::new("/a/b/../c/./d")), PathBuf::from("/a/c/d"));
        assert_eq!(clean(Path::new("/..")), PathBuf::from("/"));
        assert_eq!(expand("..", Path::new("/a/b")), PathBuf::from("/a"));
    }

    #[test]
    fn cuts_lines_to_width() {
        let mut line = Line::new(5);
        line.push("abcdefgh", "");
        assert_eq!(line.text, "abcd…");
        assert_eq!(line.width, 5);
        let mut colored = Line::new(10);
        colored.push("ab", GREEN).pad(4);
        assert_eq!(colored.width, 4);
        assert_eq!(colored.text, format!("{GREEN}ab{RESET}  "));
    }

    #[test]
    fn measures_and_cleans_text() {
        // é como e + ´ (así la guarda macos a veces) ocupa una columna; cada ideograma, dos
        assert_eq!(text_width("cafe\u{301}"), 4);
        assert_eq!(text_width("日本"), 4);
        let mut wide = Line::new(5);
        wide.push("日本語", "");
        assert_eq!((wide.text.as_str(), wide.width), ("日本…", 5));
        let mut tricky = Line::new(20);
        tricky.push("a\nb\x1b[2Jc\u{202e}", "");
        assert_eq!(tricky.text, "a?b?[2Jc?");
    }

    #[test]
    fn picks_folders_by_text() {
        assert!(fits("tools", "to"));
        assert!(!fits("tools", "ls"));
        assert!(fits("tools", "ool"));
        assert_eq!(strip_word("jotah codex", "jotah"), Some("codex"));
        assert_eq!(strip_word("Jotah", "jotah"), Some(""));
        assert_eq!(strip_word("jotahbook", "jotah"), None);
        assert_eq!(unquote(" \"mi carpeta\" "), "mi carpeta");
        assert_eq!(unquote("l'atelier"), "l'atelier");
    }

    #[test]
    fn draws_bars() {
        assert_eq!(bar(0.0, 4), "░░░░");
        assert_eq!(bar(50.0, 4), "██░░");
        assert_eq!(bar(130.0, 4), "████");
    }

    #[test]
    fn fits_any_terminal_size() {
        let dir = env::temp_dir().join(format!("jotah-code-test-{}", std::process::id()));
        for name in ["heynow", "jotahbook", "mis notas", "日本語のフォルダ", "cafe\u{301}"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        let mut screen = Screen::new(dir.clone());
        let window = |label: &str, used: f64, resets: i64| ai::Window { label: label.into(), used, resets: Some(resets) };
        let now = ai::now();
        screen.accounts = Some(
            ai::TOOLS
                .into_iter()
                .map(|tool| Account {
                    tool,
                    installed: true,
                    label: None,
                    session: Session::Yes,
                    who: Some("alguien@example.com".into()),
                    plan: Some("plus".into()),
                    windows: vec![window("5 h", 40.0, now + 3600), window("semana", 90.0, now - 10)],
                    fetched: Some(now - 4000),
                    note: None,
                })
                .collect(),
        );
        screen.input = "codex exec \"日本語 y más\"".chars().collect();
        screen.cursor = screen.input.len();
        for rows in [1, 2, 3, 4, 5, 6, 7, 12, 16, 17, 25, 26, 40] {
            for cols in [1, 2, 8, 30, 49, 50, 59, 60, 80, 200] {
                let (lines, row, col) = screen.layout(rows, cols);
                assert_eq!(lines.len(), rows, "{rows}x{cols}");
                for line in &lines {
                    assert!(line.width <= cols, "{rows}x{cols}: {}", line.text);
                    assert_eq!(visible_width(&line.text), line.width, "{rows}x{cols}: {}", line.text);
                }
                assert!((1..=rows).contains(&row) && (1..=cols).contains(&col), "{rows}x{cols}: cursor en {row},{col}");
                assert!(cols < 3 || lines[row - 1].text.contains('>'), "{rows}x{cols}: el cursor no está en la línea para escribir");
            }
        }
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reset_windows_show_zero() {
        let now = 1_000_000;
        let account = Account {
            tool: Tool::Claude,
            installed: true,
            label: None,
            session: Session::Yes,
            who: None,
            plan: None,
            windows: vec![ai::Window { label: "5 h".into(), used: 70.0, resets: Some(now - 1) }],
            fetched: None,
            note: None,
        };
        let text: String = usage(&account, now, 200).into_iter().map(|(text, _)| text).collect();
        assert!(text.contains("  0 %"), "{text}");
    }
}
