// la terminal en modo crudo para jotah code: teclas sueltas (flechas, enter, esc) sin eco, pantalla aparte y tamaño
// sin crates: en macos y linux con stty y read/ioctl de libc; en windows con la api de consola de kernel32
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Esc,
    Backspace,
    Delete,
    Tab,
    CtrlC,
    CtrlD,
    CtrlL,
    CtrlR,
    CtrlU,
    Char(char),
}

// pantalla aparte (la de antes vuelve al salir) y cursor oculto mientras se dibuja
pub const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[H";
pub const LEAVE_SCREEN: &str = "\x1b[?25h\x1b[?1049l";

pub fn write(text: &str) {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes()).ok();
    out.flush().ok();
}

// mientras vive, la terminal está en modo crudo; al soltarlo vuelve como estaba
pub struct Raw {
    imp: imp::Raw,
}

impl Raw {
    pub fn enter() -> Option<Raw> {
        imp::Raw::enter().map(|imp| Raw { imp })
    }

    // las teclas que llegaron; espera como mucho unos 100 ms, así la pantalla puede actualizarse sola
    pub fn keys(&mut self) -> Vec<Key> {
        self.imp.keys()
    }
}

// cómo estaba la terminal antes de jotah code: se vuelve a poner al salir y después de cada herramienta que se abre desde ahí,
// por si alguna la deja cambiada (en modo crudo o sin eco)
#[derive(Clone)]
pub struct Mode(imp::Mode);

impl Mode {
    pub fn save() -> Option<Mode> {
        imp::Mode::save().map(Mode)
    }

    pub fn restore(&self) {
        self.0.restore();
    }
}

// filas y columnas visibles
pub fn size() -> (usize, usize) {
    imp::size().filter(|&(rows, cols)| rows > 0 && cols > 0).unwrap_or((24, 80))
}

// un programa que corrió antes pudo dejar la entrada sin bloqueo: así read y read_line vuelven a esperar las teclas
pub fn blocking() {
    imp::blocking();
}

// convierte lo que manda la terminal (secuencias de escape y utf-8) en teclas; lo que queda a medias se guarda en pending
// (en windows las teclas llegan ya separadas, como eventos de la consola)
#[cfg_attr(windows, allow(dead_code))]
pub fn parse(bytes: &[u8], pending: &mut Vec<u8>) -> Vec<Key> {
    let mut data = std::mem::take(pending);
    data.extend_from_slice(bytes);
    let mut keys = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let byte = data[at];
        match byte {
            0x1b => {
                let Some(&next) = data.get(at + 1) else {
                    // un esc al final puede ser el principio de una flecha que llega en la próxima lectura:
                    // queda guardado y, si no llega nada más, es la tecla esc
                    pending.push(0x1b);
                    break;
                };
                if next != b'[' && next != b'O' {
                    // alt + tecla: se toma como la tecla sola, sin el esc (que cerraría jotah code)
                    at += 1;
                    continue;
                }
                // csi: parámetros y un byte final entre @ y ~
                let mut end = at + 2;
                while end < data.len() && !(0x40..=0x7e).contains(&data[end]) {
                    end += 1;
                }
                if end >= data.len() {
                    if data.len() - at < 16 {
                        pending.extend_from_slice(&data[at..]);
                    }
                    break;
                }
                let params = std::str::from_utf8(&data[at + 2..end]).unwrap_or("");
                let first = params.split(';').next().unwrap_or("");
                let key = match data[end] {
                    b'A' => Some(Key::Up),
                    b'B' => Some(Key::Down),
                    b'C' => Some(Key::Right),
                    b'D' => Some(Key::Left),
                    b'H' => Some(Key::Home),
                    b'F' => Some(Key::End),
                    b'~' => match first {
                        "1" | "7" => Some(Key::Home),
                        "4" | "8" => Some(Key::End),
                        "3" => Some(Key::Delete),
                        "5" => Some(Key::PageUp),
                        "6" => Some(Key::PageDown),
                        _ => None,
                    },
                    _ => None,
                };
                keys.extend(key);
                at = end + 1;
            }
            b'\r' | b'\n' => {
                keys.push(Key::Enter);
                // \r\n de un pegado cuenta como un solo enter
                at += if byte == b'\r' && data.get(at + 1) == Some(&b'\n') { 2 } else { 1 };
            }
            0x7f | 0x08 => {
                keys.push(Key::Backspace);
                at += 1;
            }
            b'\t' => {
                keys.push(Key::Tab);
                at += 1;
            }
            0x03 => {
                keys.push(Key::CtrlC);
                at += 1;
            }
            0x04 => {
                keys.push(Key::CtrlD);
                at += 1;
            }
            0x0c => {
                keys.push(Key::CtrlL);
                at += 1;
            }
            0x12 => {
                keys.push(Key::CtrlR);
                at += 1;
            }
            0x15 => {
                keys.push(Key::CtrlU);
                at += 1;
            }
            0x00..=0x1f => at += 1,
            _ => {
                let length = match byte {
                    0xc0..=0xdf => 2,
                    0xe0..=0xef => 3,
                    0xf0..=0xf7 => 4,
                    _ => 1,
                };
                if at + length > data.len() {
                    pending.extend_from_slice(&data[at..]);
                    break;
                }
                if let Ok(text) = std::str::from_utf8(&data[at..at + length]) {
                    keys.extend(text.chars().map(Key::Char));
                }
                at += length;
            }
        }
    }
    keys
}

#[cfg(not(windows))]
mod imp {
    use super::Key;
    use std::process::{Command, Stdio};

    extern "C" {
        fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32;
        fn fcntl(fd: i32, command: i32, ...) -> i32;
    }

    #[repr(C)]
    struct WinSize {
        rows: u16,
        cols: u16,
        x: u16,
        y: u16,
    }

    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    const TIOCGWINSZ: std::ffi::c_ulong = 0x40087468;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
    const TIOCGWINSZ: std::ffi::c_ulong = 0x5413;
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    const O_NONBLOCK: i32 = 0x4;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
    const O_NONBLOCK: i32 = 0x800;

    fn stty(args: &[&str]) -> Option<String> {
        let output = Command::new(crate::sys::system("stty")).args(args).stdin(Stdio::inherit()).stderr(Stdio::null()).output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    // sin O_NONBLOCK en la entrada (algunos programas lo dejan puesto al salir): si no, read no espera y el ciclo gira sin parar
    pub fn blocking() {
        unsafe {
            let flags = fcntl(0, F_GETFL);
            if flags >= 0 && flags & O_NONBLOCK != 0 {
                fcntl(0, F_SETFL, flags & !O_NONBLOCK);
            }
        }
    }

    #[derive(Clone)]
    pub struct Mode(String);

    impl Mode {
        pub fn save() -> Option<Mode> {
            stty(&["-g"]).filter(|saved| !saved.is_empty()).map(Mode)
        }

        pub fn restore(&self) {
            stty(&[&self.0]);
            blocking();
        }
    }

    pub struct Raw {
        saved: String,
        pending: Vec<u8>,
    }

    impl Raw {
        pub fn enter() -> Option<Raw> {
            let saved = stty(&["-g"]).filter(|saved| !saved.is_empty())?;
            // -icanon: teclas sueltas; -echo: sin eco; -isig: ctrl+c llega como tecla; -ixon y -iexten: ctrl+s, ctrl+q y ctrl+v también
            // min 0 time 1: read espera como mucho 0,1 s
            stty(&["-icanon", "-echo", "-isig", "-ixon", "-iexten", "min", "0", "time", "1"])?;
            blocking();
            Some(Raw { saved, pending: Vec::new() })
        }

        pub fn keys(&mut self) -> Vec<Key> {
            use std::io::{ErrorKind, Read};
            use std::os::unix::io::FromRawFd;
            // el fd 0 tal cual, sin el búfer de std (que esperaría más bytes); ManuallyDrop para no cerrarlo
            let mut stdin = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(0) });
            let mut buffer = [0u8; 256];
            let read = match stdin.read(&mut buffer) {
                Ok(read) => read,
                Err(error) => {
                    match error.kind() {
                        ErrorKind::WouldBlock => blocking(),
                        ErrorKind::Interrupted => {}
                        // otro error (la terminal se cerró): se espera un poco para no girar sin parar
                        _ => std::thread::sleep(std::time::Duration::from_millis(100)),
                    }
                    return Vec::new();
                }
            };
            if read == 0 {
                // nada en 0,1 s: un esc que quedó solo era la tecla esc; otra secuencia a medias se descarta
                return if std::mem::take(&mut self.pending) == [0x1b] { vec![Key::Esc] } else { Vec::new() };
            }
            super::parse(&buffer[..read], &mut self.pending)
        }
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            stty(&[&self.saved]);
        }
    }

    pub fn size() -> Option<(usize, usize)> {
        let mut size = WinSize { rows: 0, cols: 0, x: 0, y: 0 };
        for fd in [1, 0, 2] {
            if unsafe { ioctl(fd, TIOCGWINSZ, &mut size as *mut WinSize) } == 0 && size.cols > 0 {
                return Some((size.rows as usize, size.cols as usize));
            }
        }
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::Key;

    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ENABLE_PROCESSED_INPUT: u32 = 0x1;
    const ENABLE_LINE_INPUT: u32 = 0x2;
    const ENABLE_ECHO_INPUT: u32 = 0x4;
    const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x200;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x4;
    const DISABLE_NEWLINE_AUTO_RETURN: u32 = 0x8;
    const KEY_EVENT: u16 = 1;
    const WAIT_OBJECT_0: u32 = 0;
    const VK_MENU: u16 = 0x12;
    const RIGHT_ALT_PRESSED: u32 = 0x1;
    const LEFT_ALT_PRESSED: u32 = 0x2;
    const RIGHT_CTRL_PRESSED: u32 = 0x4;
    const LEFT_CTRL_PRESSED: u32 = 0x8;
    const ENHANCED_KEY: u32 = 0x100;

    // INPUT_RECORD con un KEY_EVENT_RECORD adentro (20 bytes); los otros eventos se descartan
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct InputRecord {
        event_type: u16,
        _padding: u16,
        key_down: i32,
        repeat: u16,
        virtual_key: u16,
        scan_code: u16,
        unicode: u16,
        control: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ScreenBufferInfo {
        size_x: i16,
        size_y: i16,
        cursor_x: i16,
        cursor_y: i16,
        attributes: u16,
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
        max_x: i16,
        max_y: i16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> isize;
        fn GetConsoleMode(handle: isize, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: isize, mode: u32) -> i32;
        fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
        fn ReadConsoleInputW(handle: isize, buffer: *mut InputRecord, length: u32, read: *mut u32) -> i32;
        fn GetConsoleScreenBufferInfo(handle: isize, info: *mut ScreenBufferInfo) -> i32;
    }

    #[derive(Clone)]
    pub struct Mode {
        input: u32,
        output: u32,
    }

    impl Mode {
        pub fn save() -> Option<Mode> {
            unsafe {
                let (mut input, mut output) = (0, 0);
                if GetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), &mut input) == 0 {
                    return None;
                }
                GetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), &mut output);
                Some(Mode { input, output })
            }
        }

        pub fn restore(&self) {
            unsafe {
                SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), self.input);
                if self.output != 0 {
                    SetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), self.output);
                }
            }
        }
    }

    // sin O_NONBLOCK en windows: no hay nada que arreglar
    pub fn blocking() {}

    pub struct Raw {
        input: isize,
        output: isize,
        saved: u32,
        saved_output: Option<u32>,
        // la primera mitad de un emoji (par sustituto de utf-16) que llegó sin la segunda
        high: Option<u16>,
    }

    impl Raw {
        pub fn enter() -> Option<Raw> {
            unsafe {
                let input = GetStdHandle(STD_INPUT_HANDLE);
                let mut saved = 0;
                if GetConsoleMode(input, &mut saved) == 0 {
                    return None;
                }
                // sin línea, sin eco y sin que ctrl+c sea señal: cada tecla llega como evento
                let raw = saved & !(ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_VIRTUAL_TERMINAL_INPUT);
                if SetConsoleMode(input, raw) == 0 {
                    return None;
                }
                // colores ansi (un programa que corrió antes, como codex o claude, pudo apagarlos) y el fin de línea de las terminales vt:
                // sin DISABLE_NEWLINE_AUTO_RETURN, conhost baja de línea apenas se escribe la última columna y la pantalla se corre
                let output = GetStdHandle(STD_OUTPUT_HANDLE);
                let mut mode = 0;
                let saved_output = if GetConsoleMode(output, &mut mode) != 0 {
                    SetConsoleMode(output, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN);
                    Some(mode)
                } else {
                    None
                };
                Some(Raw { input, output, saved, saved_output, high: None })
            }
        }

        pub fn keys(&mut self) -> Vec<Key> {
            let mut keys = Vec::new();
            unsafe {
                if WaitForSingleObject(self.input, 100) != WAIT_OBJECT_0 {
                    return keys;
                }
                let mut records = [InputRecord::default(); 64];
                let mut count = 0;
                if ReadConsoleInputW(self.input, records.as_mut_ptr(), records.len() as u32, &mut count) == 0 {
                    return keys;
                }
                let mut units: Vec<u16> = self.high.take().into_iter().collect();
                for record in &records[..count.min(records.len() as u32) as usize] {
                    if record.event_type != KEY_EVENT {
                        continue;
                    }
                    if record.key_down == 0 {
                        // alt + un número del teclado numérico (alt+164 es ñ): el carácter llega al soltar alt
                        if record.virtual_key == VK_MENU && record.unicode != 0 {
                            units.push(record.unicode);
                        }
                        continue;
                    }
                    let alt = record.control & (LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED) != 0;
                    let ctrl = record.control & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) != 0;
                    // mientras se escribe ese número, las teclas del teclado numérico no son flechas
                    // (alt gr es ctrl + alt y sí escribe; las flechas de siempre traen ENHANCED_KEY)
                    if alt && !ctrl && record.unicode == 0 && record.control & ENHANCED_KEY == 0 {
                        continue;
                    }
                    let repeat = record.repeat.max(1);
                    let special = match record.virtual_key {
                        0x26 => Some(Key::Up),
                        0x28 => Some(Key::Down),
                        0x25 => Some(Key::Left),
                        0x27 => Some(Key::Right),
                        0x24 => Some(Key::Home),
                        0x23 => Some(Key::End),
                        0x21 => Some(Key::PageUp),
                        0x22 => Some(Key::PageDown),
                        0x2e => Some(Key::Delete),
                        _ => match record.unicode {
                            0x0d => Some(Key::Enter),
                            0x1b => Some(Key::Esc),
                            // 0x7f es ctrl + borrar
                            0x08 | 0x7f => Some(Key::Backspace),
                            0x09 => Some(Key::Tab),
                            0x03 => Some(Key::CtrlC),
                            0x04 => Some(Key::CtrlD),
                            0x0c => Some(Key::CtrlL),
                            0x12 => Some(Key::CtrlR),
                            0x15 => Some(Key::CtrlU),
                            _ => None,
                        },
                    };
                    if let Some(key) = special {
                        keys.extend(String::from_utf16_lossy(&units).chars().map(Key::Char));
                        units.clear();
                        keys.extend(std::iter::repeat(key).take(repeat as usize));
                    } else if record.unicode >= 0x20 {
                        units.extend(std::iter::repeat(record.unicode).take(repeat as usize));
                    }
                }
                // si la primera mitad de un emoji quedó al final, espera a la segunda en la próxima lectura
                if units.last().is_some_and(|unit| (0xd800..=0xdbff).contains(unit)) {
                    self.high = units.pop();
                }
                keys.extend(String::from_utf16_lossy(&units).chars().map(Key::Char));
            }
            keys
        }
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            unsafe {
                SetConsoleMode(self.input, self.saved);
                if let Some(mode) = self.saved_output {
                    SetConsoleMode(self.output, mode);
                }
            }
        }
    }

    pub fn size() -> Option<(usize, usize)> {
        let mut info = ScreenBufferInfo::default();
        if unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) } == 0 {
            return None;
        }
        let rows = (info.bottom - info.top + 1).max(0) as usize;
        let cols = (info.right - info.left + 1).max(0) as usize;
        Some((rows, cols))
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, Key};

    #[test]
    fn parses_keys() {
        let mut pending = Vec::new();
        assert_eq!(parse(b"\x1b[A\x1b[B\x1bOC\x1b[1;5D", &mut pending), vec![Key::Up, Key::Down, Key::Right, Key::Left]);
        assert_eq!(parse(b"\x1b[5~\x1b[3~\x7f\r\n", &mut pending), vec![Key::PageUp, Key::Delete, Key::Backspace, Key::Enter]);
        assert_eq!(parse("añ".as_bytes(), &mut pending), vec![Key::Char('a'), Key::Char('ñ')]);
        assert!(pending.is_empty());
        // alt + tecla: la tecla sola
        assert_eq!(parse(b"\x1bx", &mut pending), vec![Key::Char('x')]);
    }

    #[test]
    fn keeps_split_sequences() {
        let mut pending = Vec::new();
        assert_eq!(parse(b"x\x1b[", &mut pending), vec![Key::Char('x')]);
        assert_eq!(parse(b"A", &mut pending), vec![Key::Up]);
        let bytes = "é".as_bytes();
        assert_eq!(parse(&bytes[..1], &mut pending), vec![]);
        assert_eq!(parse(&bytes[1..], &mut pending), vec![Key::Char('é')]);
        // un esc solo al final espera: puede ser el principio de una flecha cortada en dos lecturas
        assert_eq!(parse(b"\x1b", &mut pending), vec![]);
        assert_eq!(pending, vec![0x1b]);
        assert_eq!(parse(b"[B", &mut pending), vec![Key::Down]);
        assert!(pending.is_empty());
    }
}
