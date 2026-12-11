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
// los comandos de jotah que se corren fuera de la pantalla y vuelven con enter
const JOTAH: [&str; 7] = ["login", "logout", "book", "update", "version", "pass", "afk"];
const HELP: [(&str, &str); 11] = [
    ("↑ ↓  pgup pgdn", "elige una carpeta"),
    ("enter", "entra a la carpeta elegida, o corre lo que escribiste"),
    ("← →", "sube a la carpeta de arriba / entra a la elegida"),
    ("escribir", "elige la carpeta que empieza así; enter entra"),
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
    input: Vec<char>,
    cursor: usize,
    // (es error, texto); se borra con la próxima tecla
    message: Option<(bool, String)>,
    help: bool,
    accounts: Option<Vec<Account>>,
    loading: Option<Receiver<Vec<Account>>>,
    loaded: Instant,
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

    fn push(&mut self, text: &str, style: &str) -> &mut Line {
        let room = self.max.saturating_sub(self.width);
        if room == 0 || text.is_empty() {
            return self;
        }
        let count = text.chars().count();
        let shown: String = if count <= room { text.to_string() } else { text.chars().take(room - 1).chain(['…']).collect() };
        self.width += shown.chars().count();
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

fn folders(dir: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(dir)?
        .flatten()
        .take(5000)
        .filter(|entry| !hidden(entry) && entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    Ok(names)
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
                // así las herramientas y los comandos que se abran desde acá arrancan en esta carpeta
                env::set_current_dir(&self.dir).ok();
            }
            Err(error) => self.message = Some((true, format!("no pude abrir {}: {error}", home_relative(&dir)))),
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

    fn load_accounts(&mut self) {
        if self.loading.is_some() {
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
                }
                Err(mpsc::TryRecvError::Disconnected) => self.loading = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.loading.is_none() && self.loaded.elapsed() > REFRESH {
            self.load_accounts();
        }
    }

    fn text(&self) -> String {
        self.input.iter().collect()
    }

    // al escribir, queda elegida la primera carpeta que empieza así (o que lo contiene)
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
            .or_else(|| self.entries.iter().position(|name| name.to_lowercase().contains(&text)));
        if let Some(index) = found {
            self.selected = index + offset;
        }
    }

    fn matching(&self, text: &str) -> Option<String> {
        let text = text.to_lowercase();
        let name = self.name(self.selected)?;
        (name != ".." && name.to_lowercase().contains(&text)).then(|| name.to_string())
    }

    fn move_selection(&mut self, delta: isize) {
        let rows = self.rows();
        if rows == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).clamp(0, rows as isize - 1) as usize;
    }

    fn handle(&mut self, key: Key, page: usize) -> Action {
        if self.help && !matches!(key, Key::CtrlC | Key::CtrlD) {
            self.help = false;
            return Action::None;
        }
        self.message = None;
        let empty = self.input.is_empty();
        match key {
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-(page.max(1) as isize)),
            Key::PageDown => self.move_selection(page.max(1) as isize),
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
                self.load_accounts();
                self.message = Some((false, "leyendo las cuentas…".into()));
            }
            Key::Char('?') if empty => self.help = true,
            Key::Char(c) => {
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
        let mut tokens = crate::tokenize(&text);
        if tokens.first().is_some_and(|token| token.eq_ignore_ascii_case("jotah")) {
            tokens.remove(0);
        }
        let Some(first) = tokens.first().map(|token| token.to_lowercase()) else { return Action::None };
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
            "cd" => self.go(&tokens[1..].join(" ")),
            ".." => self.go_up(),
            "~" => self.open(crate::home(), None),
            "?" | "ayuda" | "help" => self.help = true,
            "clear" | "cls" => {}
            "code" => self.message = Some((false, "ya estás en jotah code".into())),
            _ => {
                if let Some(name) = self.matching(&text) {
                    let target = self.dir.join(name);
                    self.open(target, None);
                } else if expand(&text, &self.dir).is_dir() {
                    self.go(&text);
                } else {
                    self.message = Some((true, format!("X {text}: no es un comando de jotah ni una carpeta de acá (? para ver qué hay)")));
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
            if line.max.saturating_sub(line.width) >= text.chars().count() {
                line.push(&text, DIM);
            }
        }
        lines(first, second)
    }

    // la pantalla entera y dónde va el cursor (fila y columna, desde 1)
    fn render(&mut self, rows: usize, cols: usize) -> (String, usize, usize) {
        let cols = cols.max(20);
        // tres tamaños: cuentas en dos filas cada una, en una fila, o todo sin cajas para terminales chicas
        let two = rows >= 26 && cols >= 60;
        let compact = !two && (rows < 17 || cols < 50);
        let fixed = if compact { 6 } else if two { 16 } else { 13 };
        let list_rows = rows.saturating_sub(fixed).max(1);
        let inner = cols.saturating_sub(4);
        let now = ai::now();
        let mut lines: Vec<String> = Vec::new();
        let boxed = |content: Line| -> String {
            let mut content = content;
            content.pad(inner);
            format!("{DIM}│{RESET} {} {DIM}│{RESET}", content.text)
        };
        let who_width = self
            .accounts
            .as_ref()
            .and_then(|accounts| {
                accounts
                    .iter()
                    .filter(|account| account.installed && account.session != Session::No)
                    .map(|account| {
                        account.who.as_ref().map_or(10, |who| who.chars().count())
                            + account.plan.as_ref().map_or(0, |plan| plan.chars().count() + 3)
                            + account.label.map_or(0, |label| label.chars().count() + 3)
                    })
                    .max()
            })
            .unwrap_or(10)
            .min(inner / 3);
        let dir = home_relative(&self.dir);
        let build = crate::update::BUILD.map(|build| format!(" build {build} ")).unwrap_or_default();

        // arriba: título, carpeta y cuentas
        if compact {
            let mut title = Line::new(cols);
            title.push("jotah code", &format!("{GREEN}{BOLD}")).push("  ", "").push(&dir, BOLD);
            lines.push(title.text);
            for tool in ai::TOOLS {
                lines.extend(self.account_lines(tool, cols, who_width, now, false).into_iter().map(|line| line.text));
            }
        } else {
            let title = " jotah code ";
            let dashes = cols.saturating_sub(4 + title.chars().count() + build.chars().count());
            lines.push(format!("{DIM}╭─{RESET}{GREEN}{BOLD}{title}{RESET}{DIM}{}{build}─╮{RESET}", "─".repeat(dashes)));
            let mut path = Line::new(inner);
            path.push(&dir, BOLD);
            lines.push(boxed(path));
            lines.push(boxed(Line::new(inner)));
            for tool in ai::TOOLS {
                lines.extend(self.account_lines(tool, inner, who_width, now, two).into_iter().map(boxed));
            }
            lines.push(format!("{DIM}╰{}╯{RESET}", "─".repeat(cols.saturating_sub(2))));
            lines.push(String::new());
        }

        // al medio: las carpetas (o la ayuda)
        let mut middle: Vec<String> = Vec::new();
        if self.help {
            for (keys, what) in HELP {
                let mut line = Line::new(cols);
                line.push("  ", "").push(&format!("{keys:<24}"), GREEN).push(what, "");
                middle.push(line.text);
            }
        } else if self.rows() == 0 {
            let mut line = Line::new(cols);
            line.push("  no hay carpetas acá", DIM);
            middle.push(line.text);
        } else {
            let total = self.rows();
            let capacity = if total > list_rows { list_rows.saturating_sub(1).max(1) } else { list_rows };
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
                middle.push(line.text);
            }
            if total > capacity {
                let mut line = Line::new(cols);
                line.push(&format!("   {} de {}", self.selected + 1, total), DIM);
                middle.push(line.text);
            }
        }
        middle.truncate(list_rows);
        middle.resize(list_rows, String::new());
        lines.extend(middle);

        // abajo: la línea para escribir y la ayuda corta (o el último mensaje)
        let prompt_width = if compact { cols.saturating_sub(2) } else { inner.saturating_sub(2) };
        let start = if self.cursor >= prompt_width { self.cursor + 1 - prompt_width } else { 0 };
        let visible: String = self.input.iter().skip(start).take(prompt_width).collect();
        let mut input = Line::new(if compact { cols } else { inner });
        input.push("> ", GREEN);
        if self.input.is_empty() {
            input.push("escribe claude, codex o gemini para trabajar en esta carpeta · ? ayuda", DIM);
        } else {
            input.push(&visible, "");
        }
        let cursor_column = 2 + self.cursor - start;
        let (cursor_row, cursor_col);
        if compact {
            lines.push(input.text);
            cursor_row = lines.len();
            cursor_col = cursor_column + 1;
        } else {
            lines.push(String::new());
            lines.push(format!("{DIM}╭{}╮{RESET}", "─".repeat(cols.saturating_sub(2))));
            lines.push(boxed(input));
            cursor_row = lines.len();
            cursor_col = cursor_column + 3;
            lines.push(format!("{DIM}╰{}╯{RESET}", "─".repeat(cols.saturating_sub(2))));
        }
        let mut hint = Line::new(cols);
        match &self.message {
            Some((true, text)) => hint.push(&format!("  {text}"), RED),
            Some((false, text)) => hint.push(&format!("  {text}"), GREEN),
            None => hint.push("  ↑↓ elegir · enter entrar · ← volver · ? ayuda · esc salir", DIM),
        };
        lines.push(hint.text);
        lines.truncate(rows.max(1));

        let mut frame = String::from("\x1b[?25l\x1b[H");
        frame.push_str(&lines.join("\x1b[K\r\n"));
        frame.push_str("\x1b[K\x1b[J");
        frame.push_str(&format!("\x1b[{};{}H\x1b[?25h", cursor_row.min(rows.max(1)), cursor_col.min(cols)));
        (frame, cursor_row, cursor_col)
    }
}

// el consumo, con el detalle que entre: barras y cuándo vuelve a cero, solo barras, o solo porcentajes
fn usage(account: &Account, now: i64, room: usize) -> Vec<(String, &'static str)> {
    let mut pieces: Vec<(String, &'static str)> = Vec::new();
    for level in [3, 2, 1] {
        pieces.clear();
        for (index, window) in account.windows.iter().enumerate() {
            let style = percent_style(window.used);
            if index > 0 {
                pieces.push(("   ".into(), ""));
            }
            pieces.push((format!("{:<7}", window.label), DIM));
            if level >= 2 {
                pieces.push((format!("{} ", bar(window.used, 10)), style));
            }
            pieces.push((format!("{:>3.0} %", window.used), style));
            if level == 3 {
                let reset = window.resets.filter(|resets| *resets > now).map(|resets| format!(" ↻ {}", ai::span(resets - now))).unwrap_or_default();
                pieces.push((format!("{reset:<14}"), DIM));
            }
        }
        if pieces.iter().map(|(text, _)| text.chars().count()).sum::<usize>() <= room {
            break;
        }
    }
    pieces
}

// sale de la pantalla de jotah code, corre algo con la terminal normal y vuelve
fn outside<T>(raw: &mut Option<term::Raw>, work: impl FnOnce() -> T) -> T {
    term::write(term::LEAVE_SCREEN);
    raw.take();
    let result = work();
    *raw = term::Raw::enter();
    term::write(term::ENTER_SCREEN);
    result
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
    screen.load_accounts();
    let Some(first) = term::Raw::enter() else { return Ok(crate::fail("no pude poner la terminal en modo jotah code")) };
    let mut raw = Some(first);
    term::write(term::ENTER_SCREEN);
    let mut last = String::new();
    loop {
        screen.poll();
        let (rows, cols) = term::size();
        let (frame, _, _) = screen.render(rows, cols);
        if frame != last {
            term::write(&frame);
            last = frame;
        }
        let Some(terminal) = raw.as_mut() else { break };
        let page = rows.saturating_sub(14).max(1);
        let mut action = Action::None;
        for key in terminal.keys() {
            action = screen.handle(key, page);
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
                let code = outside(&mut raw, || {
                    let code = ai::launch(tool, &args, &dir);
                    if !args.is_empty() {
                        pause();
                    }
                    code
                });
                match code {
                    Ok(0) | Ok(130) => {}
                    Ok(code) => screen.message = Some((true, format!("{} terminó con código {code}", tool.name()))),
                    Err(error) => screen.message = Some((true, format!("no pude abrir {}: {error}", tool.name()))),
                }
                screen.load_accounts();
                last.clear();
            }
            Action::Jotah(tokens) => {
                outside(&mut raw, || {
                    crate::execute(tokens);
                    pause();
                });
                screen.load_accounts();
                last.clear();
            }
        }
    }
    term::write(term::LEAVE_SCREEN);
    drop(raw);
    Ok(0)
}

fn is_command(word: &str) -> bool {
    Tool::from(word).is_some() || JOTAH.contains(&word) || crate::EXIT.contains(&word) || matches!(word, "cd" | ".." | "~" | "?" | "ayuda" | "help" | "clear" | "cls" | "code" | "jotah")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn draws_bars() {
        assert_eq!(bar(0.0, 4), "░░░░");
        assert_eq!(bar(50.0, 4), "██░░");
        assert_eq!(bar(130.0, 4), "████");
    }
}
