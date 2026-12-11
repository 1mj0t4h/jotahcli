// lo que depende del sistema: bytes aleatorios, leer sin mostrar, ctrl+c y colores en la consola
// en windows se llama directo a kernel32 y bcrypt, sin crates

#[cfg(windows)]
mod imp {
    use std::io::{self, BufRead, Write};

    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ENABLE_ECHO_INPUT: u32 = 0x4;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x4;
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x2;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> isize;
        fn GetConsoleMode(handle: isize, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: isize, mode: u32) -> i32;
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
        fn SetConsoleTitleW(title: *const u16) -> i32;
    }

    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(algorithm: isize, buffer: *mut u8, length: u32, flags: u32) -> i32;
    }

    pub fn random(buffer: &mut [u8]) -> io::Result<()> {
        let status = unsafe { BCryptGenRandom(0, buffer.as_mut_ptr(), buffer.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status == 0 { Ok(()) } else { Err(io::Error::other(format!("BCryptGenRandom falló ({status:#x})"))) }
    }

    unsafe extern "system" fn ignore(_event: u32) -> i32 {
        1
    }

    // ctrl+c no cierra jotah (el comando que corre, como afk, sí lo recibe); colores ansi en conhost; título de la ventana
    pub fn setup_console() {
        unsafe {
            SetConsoleCtrlHandler(Some(ignore), 1);
            let output = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut mode = 0;
            if GetConsoleMode(output, &mut mode) != 0 {
                SetConsoleMode(output, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
            let title: Vec<u16> = "jotah".encode_utf16().chain([0]).collect();
            SetConsoleTitleW(title.as_ptr());
        }
    }

    // en windows el manejador de jotah no se hereda: el comando hijo recibe ctrl+c igual
    pub fn ctrl_c_for(_command: &mut std::process::Command) {}

    pub fn read_hidden() -> io::Result<Option<String>> {
        let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let mut mode = 0;
        let console = unsafe { GetConsoleMode(input, &mut mode) } != 0;
        if console {
            unsafe { SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT) };
        }
        let mut line = String::new();
        let read = io::stdin().lock().read_line(&mut line);
        if console {
            unsafe { SetConsoleMode(input, mode) };
        }
        println!();
        io::stdout().flush().ok();
        Ok(if read? == 0 { None } else { Some(line.trim_end_matches(['\r', '\n']).to_string()) })
    }
}

#[cfg(not(windows))]
mod imp {
    use std::fs::File;
    use std::io::{self, BufRead, Read, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }

    pub fn random(buffer: &mut [u8]) -> io::Result<()> {
        File::open("/dev/urandom")?.read_exact(buffer)
    }

    pub fn setup_console() {
        // SIGINT = 2, SIG_IGN = 1: ctrl+c no cierra jotah
        unsafe { signal(2, 1) };
    }

    // un SIG_IGN sí se hereda: el comando hijo (node en jotah book) vuelve a cerrarse con ctrl+c
    pub fn ctrl_c_for(command: &mut Command) {
        use std::os::unix::process::CommandExt;
        unsafe {
            command.pre_exec(|| {
                signal(2, 0);
                Ok(())
            });
        }
    }

    // un programa del sistema por su ruta fija (/bin/stty, /usr/bin/security): así no lo reemplaza otro con el mismo nombre en el path
    pub fn system(name: &str) -> PathBuf {
        ["/bin", "/usr/bin", "/sbin", "/usr/sbin"]
            .iter()
            .map(|dir| Path::new(dir).join(name))
            .find(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from(name))
    }

    fn stty(argument: &str) -> bool {
        Command::new(system("stty")).arg(argument).stdin(Stdio::inherit()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    }

    pub fn read_hidden() -> io::Result<Option<String>> {
        let hidden = stty("-echo");
        let mut line = String::new();
        let read = io::stdin().lock().read_line(&mut line);
        if hidden {
            stty("echo");
        }
        println!();
        io::stdout().flush().ok();
        Ok(if read? == 0 { None } else { Some(line.trim_end_matches(['\r', '\n']).to_string()) })
    }
}

pub use imp::{ctrl_c_for, random, read_hidden, setup_console};
#[cfg(not(windows))]
pub use imp::system;
