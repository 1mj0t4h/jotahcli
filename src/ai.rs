// las tres herramientas de ia de jotah code: codex (openai), claude (anthropic) y gemini (google, que para cuentas personales es antigravity, agy)
// jotah codex|claude|gemini las abre en la carpeta actual; jotah login y jotah logout usan el login de cada una
// seguridad (jotahcli es público): jotah no usa, no guarda, no muestra ni manda tokens o claves. cada herramienta hace su propio login
// y lo guarda donde siempre (el llavero del sistema o su carpeta), igual que al usarla directo. de cada una jotah solo toma
// lo que no es secreto: si hay sesión, la cuenta, el plan y el porcentaje de uso. lo que corre por detrás para eso arranca en
// tu carpeta personal, no en la que estás mirando
use crate::json::Json;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tool {
    Codex,
    Claude,
    Gemini,
}

pub const TOOLS: [Tool; 3] = [Tool::Codex, Tool::Claude, Tool::Gemini];

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Codex => "codex",
            Tool::Claude => "claude",
            Tool::Gemini => "gemini",
        }
    }

    pub fn from(name: &str) -> Option<Tool> {
        TOOLS.into_iter().find(|tool| tool.name().eq_ignore_ascii_case(name))
    }

    // cómo instalarla, con el instalador oficial de cada una
    pub fn install(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Tool::Codex, true) => "powershell -ExecutionPolicy ByPass -c \"irm https://chatgpt.com/codex/install.ps1 | iex\"",
            (Tool::Codex, false) => "npm install -g @openai/codex",
            (Tool::Claude, true) => "irm https://claude.ai/install.ps1 | iex   (en powershell)",
            (Tool::Claude, false) => "curl -fsSL https://claude.ai/install.sh | bash",
            (Tool::Gemini, true) => "irm https://antigravity.google/cli/install.ps1 | iex   (en powershell)",
            (Tool::Gemini, false) => "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        }
    }
}

// dónde está el ejecutable y, si no es el de siempre, de dónde salió (agy, el de vscode)
pub struct Program {
    pub path: PathBuf,
    pub label: Option<&'static str>,
}

fn is_program(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

// el programa en el path; en windows también los .cmd que deja npm
fn which(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    let extensions: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| extensions.iter().map(move |extension| dir.join(format!("{name}{extension}"))))
        .find(|candidate| is_program(candidate))
}

fn first(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|path| is_program(path))
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn local_app_data() -> PathBuf {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| crate::home().join("AppData").join("Local"))
}

fn app_data() -> PathBuf {
    env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| crate::home().join("AppData").join("Roaming"))
}

// las carpetas donde los instaladores dejan el programa aunque no esté en el path de esta terminal
fn known(tool: Tool) -> Vec<PathBuf> {
    let home = crate::home();
    let mut list = vec![home.join(".local").join("bin").join(exe(tool.name()))];
    if cfg!(windows) {
        list.push(app_data().join("npm").join(format!("{}.cmd", tool.name())));
        list.push(local_app_data().join("Microsoft").join("WinGet").join("Links").join(exe(tool.name())));
        if tool == Tool::Codex {
            list.push(local_app_data().join("Programs").join("OpenAI").join("Codex").join("bin").join("codex.exe"));
            list.push(codex_home().join("packages").join("standalone").join("current").join("bin").join("codex.exe"));
        }
    } else {
        list.push(PathBuf::from("/opt/homebrew/bin").join(tool.name()));
        list.push(PathBuf::from("/usr/local/bin").join(tool.name()));
        if tool == Tool::Codex {
            list.push(codex_home().join("packages").join("standalone").join("current").join("bin").join("codex"));
        }
        if tool == Tool::Claude {
            list.push(home.join(".claude").join("local").join("claude"));
        }
    }
    list
}

// el claude que trae la extensión de vscode (o cursor): el mismo programa, sirve si no está instalado aparte
fn editor_claude() -> Option<PathBuf> {
    let mut best: Option<(Vec<u32>, PathBuf)> = None;
    for root in [".vscode", ".vscode-insiders", ".cursor", ".windsurf"] {
        let Ok(entries) = fs::read_dir(crate::home().join(root).join("extensions")) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(rest) = name.strip_prefix("anthropic.claude-code-") else { continue };
            let version: Vec<u32> = rest.split('-').next().unwrap_or("").split('.').map(|part| part.parse().unwrap_or(0)).collect();
            let binary = entry.path().join("resources").join("native-binary").join(exe("claude"));
            if is_program(&binary) && best.as_ref().map_or(true, |(newest, _)| version > *newest) {
                best = Some((version, binary));
            }
        }
    }
    best.map(|(_, path)| path)
}

pub fn find(tool: Tool) -> Option<Program> {
    let plain = |path: PathBuf| Program { path, label: None };
    match tool {
        Tool::Codex => which("codex").or_else(|| first(known(tool))).map(plain),
        Tool::Claude => which("claude")
            .or_else(|| first(known(tool)))
            .map(plain)
            .or_else(|| editor_claude().map(plain)),
        // las cuentas personales de google pasaron de gemini cli a antigravity (agy) en junio de 2026
        Tool::Gemini => which("agy")
            .or_else(|| first([gemini_home().join("bin").join(exe("agy"))]))
            .map(|path| Program { path, label: Some("antigravity") })
            .or_else(|| which("gemini").or_else(|| first(known(tool))).map(plain)),
    }
}

fn is_agy(program: &Program) -> bool {
    program.label == Some("antigravity")
}

fn codex_home() -> PathBuf {
    env::var_os("CODEX_HOME").filter(|value| !value.is_empty()).map(PathBuf::from).unwrap_or_else(|| crate::home().join(".codex"))
}

fn gemini_home() -> PathBuf {
    env::var_os("GEMINI_CLI_HOME").filter(|value| !value.is_empty()).map(PathBuf::from).unwrap_or_else(crate::home).join(".gemini")
}

fn claude_json() -> PathBuf {
    match env::var_os("CLAUDE_CONFIG_DIR").filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(".claude.json"),
        None => crate::home().join(".claude.json"),
    }
}

fn not_installed(tool: Tool) -> String {
    format!("{} no está instalado; instálalo con: {}", tool.name(), tool.install())
}

// en windows, cmd.exe (el que corre los .cmd que deja npm) busca primero en la carpeta actual: con esto no lo hace,
// así un repo con su propio node.exe no se cuela cuando el .cmd llama a node
fn no_current_dir(command: &mut Command) {
    if cfg!(windows) {
        command.env("NoDefaultCurrentDirectoryInExePath", "1");
    }
}

fn is_script(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat"))
}

// tu carpeta personal (o la temporal si no hay): donde corre lo que jotah abre por detrás
fn safe_dir() -> PathBuf {
    let home = crate::home();
    if home.is_absolute() && home.is_dir() { home } else { env::temp_dir() }
}

// lo que jotah corre por detrás para leer las cuentas arranca en tu carpeta personal y no en la que estás mirando
fn background(path: &Path) -> Command {
    let mut command = Command::new(path);
    command.current_dir(safe_dir());
    no_current_dir(&mut command);
    command
}

// el código con que terminó: 130 si se cortó con ctrl+c (128 + la señal en macos y linux, STATUS_CONTROL_C_EXIT en windows)
fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    match status.code() {
        Some(code) if code as u32 == 0xC000_013A => 130,
        Some(code) => code,
        None => 1,
    }
}

fn run(program: &Program, args: &[&str], extra: &[String], dir: &Path, env: &[(&str, &str)]) -> io::Result<i32> {
    let mut command = Command::new(&program.path);
    command.args(args).args(extra).current_dir(dir).envs(env.iter().copied());
    if is_script(&program.path) {
        no_current_dir(&mut command);
    }
    crate::sys::ctrl_c_for(&mut command);
    Ok(exit_code(command.status()?))
}

// jotah codex|claude|gemini [lo que sea]: la abre en dir con tu sesión, y lo que venga después se lo pasa tal cual
pub fn launch(tool: Tool, args: &[String], dir: &Path) -> io::Result<i32> {
    let Some(program) = find(tool) else { return Ok(crate::fail(&not_installed(tool))) };
    run(&program, &[], args, dir, &[])
}

fn pick(args: &[String], verb: &str) -> Result<Tool, i32> {
    match args.first().and_then(|name| Tool::from(name)) {
        Some(tool) => Ok(tool),
        None => Err(crate::fail(&format!("uso: jotah {verb} codex|claude|gemini"))),
    }
}

// jotah login codex|claude|gemini: el login oficial de cada una, en el navegador
pub fn login(args: &[String]) -> io::Result<i32> {
    let tool = match pick(args, "login") {
        Ok(tool) => tool,
        Err(code) => return Ok(code),
    };
    let Some(program) = find(tool) else { return Ok(crate::fail(&not_installed(tool))) };
    let home = crate::home();
    let extra = &args[1..];
    match tool {
        Tool::Codex => run(&program, &["login"], extra, &home, &[]),
        Tool::Claude => run(&program, &["auth", "login"], extra, &home, &[]),
        Tool::Gemini if is_agy(&program) => {
            println!("antigravity pide la cuenta de google al abrirse si no hay sesión; cuando entres puedes salir");
            run(&program, &[], extra, &home, &[])
        }
        Tool::Gemini => {
            println!("gemini pide la cuenta de google al abrirse si no hay sesión; cuando entres puedes salir con /quit");
            run(&program, &[], extra, &home, &[("GOOGLE_GENAI_USE_GCA", "true")])
        }
    }
}

// jotah logout codex|claude|gemini: cierra la sesión de esa herramienta en esta máquina
pub fn logout(args: &[String]) -> io::Result<i32> {
    let tool = match pick(args, "logout") {
        Ok(tool) => tool,
        Err(code) => return Ok(code),
    };
    let home = crate::home();
    match (tool, find(tool)) {
        (Tool::Codex, Some(program)) => run(&program, &["logout"], &[], &home, &[]),
        (Tool::Claude, Some(program)) => run(&program, &["auth", "logout"], &[], &home, &[]),
        (Tool::Gemini, program) => {
            // lo mismo que /auth logout de gemini cli: borra su archivo de sesión y deja la cuenta como anterior
            let creds = gemini_home().join("oauth_creds.json");
            let had = creds.exists();
            if had {
                fs::remove_file(&creds)?;
                forget_google_account()?;
                println!("listo: se cerró la sesión de gemini cli");
            }
            if program.as_ref().is_some_and(is_agy) {
                println!("antigravity guarda su sesión aparte y no tiene un comando para cerrarla desde afuera: ábrelo con jotah gemini y ciérrala ahí");
            } else if !had {
                println!("gemini no tenía sesión en esta máquina");
            }
            Ok(0)
        }
        (tool, None) => Ok(crate::fail(&not_installed(tool))),
    }
}

fn json_text(text: &str) -> String {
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

fn forget_google_account() -> io::Result<()> {
    let file = gemini_home().join("google_accounts.json");
    let Some(json) = fs::read_to_string(&file).ok().and_then(|text| Json::parse(&text)) else { return Ok(()) };
    let mut old: Vec<String> = json.get("old").map(Json::list).unwrap_or(&[]).iter().filter_map(Json::str).map(String::from).collect();
    if let Some(active) = json.get("active").and_then(Json::str) {
        if !old.iter().any(|account| account == active) {
            old.push(active.to_string());
        }
    }
    let list: Vec<String> = old.iter().map(|account| json_text(account)).collect();
    fs::write(&file, format!("{{\n  \"active\": null,\n  \"old\": [{}]\n}}", list.join(", ")))
}

// ---------- cuentas y consumo (solo datos que no son secretos) ----------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Session {
    Yes,
    No,
    Unknown,
}

// una ventana de uso: "5 h" o "semana", el porcentaje usado y cuándo vuelve a cero (segundos unix)
#[derive(Debug, Clone)]
pub struct Window {
    pub label: String,
    pub used: f64,
    pub resets: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Account {
    pub tool: Tool,
    pub installed: bool,
    pub label: Option<&'static str>,
    pub session: Session,
    pub who: Option<String>,
    pub plan: Option<String>,
    pub windows: Vec<Window>,
    // de cuándo son los datos de consumo (segundos unix), si no son de recién
    pub fetched: Option<i64>,
    pub note: Option<String>,
}

impl Account {
    fn new(tool: Tool, program: Option<&Program>) -> Account {
        Account {
            tool,
            installed: program.is_some(),
            label: program.and_then(|program| program.label),
            session: Session::Unknown,
            who: None,
            plan: None,
            windows: Vec::new(),
            fetched: None,
            note: None,
        }
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs() as i64).unwrap_or(0)
}

// las tres a la vez (cada una tarda lo que tarda su programa en contestar)
pub fn accounts() -> Vec<Account> {
    let handles: Vec<_> = TOOLS.into_iter().map(|tool| thread::spawn(move || account(tool))).collect();
    handles.into_iter().zip(TOOLS).map(|(handle, tool)| handle.join().unwrap_or_else(|_| Account::new(tool, None))).collect()
}

pub fn account(tool: Tool) -> Account {
    let program = find(tool);
    match tool {
        Tool::Codex => codex_account(program.as_ref()),
        Tool::Claude => claude_account(program.as_ref()),
        Tool::Gemini => gemini_account(program.as_ref()),
    }
}

// corre un programa sin mostrar nada y devuelve su código y lo que escribió en stdout, o None si tardó más de la cuenta
fn quiet(mut command: Command, limit: Duration) -> Option<(i32, String)> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut text = String::new();
        stdout.read_to_string(&mut text).ok();
        text
    });
    let status = wait(&mut child, limit)?;
    Some((status, reader.join().unwrap_or_default()))
}

fn wait(child: &mut Child, limit: Duration) -> Option<i32> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().unwrap_or(1)),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            _ => {
                child.kill().ok();
                child.wait().ok();
                return None;
            }
        }
    }
}

fn window_label(minutes: f64) -> String {
    match minutes.round() as i64 {
        300 => "5 h".into(),
        1440 => "día".into(),
        10080 => "semana".into(),
        m if m > 0 && m % 1440 == 0 => format!("{} d", m / 1440),
        m if m > 0 && m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{m} min"),
    }
}

// codex: su app-server (el mismo que usa la app de escritorio) contesta la cuenta y los límites al día;
// el token lo maneja codex adentro, jotah solo ve el resultado. si no contesta, se usa lo último que codex dejó en sus sesiones
fn codex_account(program: Option<&Program>) -> Account {
    let mut account = Account::new(Tool::Codex, program);
    if let Some((who, limits)) = program.and_then(|program| codex_server(&program.path)) {
        match who.as_ref().and_then(|result| result.get("account")) {
            Some(info @ Json::Object(_)) => {
                account.session = Session::Yes;
                match info.get("type").and_then(Json::str) {
                    Some("chatgpt") => {
                        account.who = info.get("email").and_then(Json::str).map(String::from);
                        account.plan = info.get("planType").and_then(Json::str).map(String::from);
                    }
                    Some("apiKey") => account.who = Some("api key".into()),
                    Some(other) => account.who = Some(other.to_string()),
                    None => {}
                }
            }
            Some(Json::Null) => account.session = Session::No,
            _ => {}
        }
        if let Some(limits) = limits.as_ref().and_then(|result| result.get("rateLimits")) {
            for key in ["primary", "secondary"] {
                let Some(window) = limits.get(key) else { continue };
                let (Some(used), Some(minutes)) = (window.get("usedPercent").and_then(Json::num), window.get("windowDurationMins").and_then(Json::num)) else { continue };
                account.windows.push(Window { label: window_label(minutes), used, resets: window.get("resetsAt").and_then(Json::num).map(|at| at as i64) });
            }
            if account.plan.is_none() {
                account.plan = limits.get("planType").and_then(Json::str).map(String::from);
            }
        }
    }
    if let (Session::Unknown, Some(program)) = (account.session, program) {
        // codex viejo o sin red: login status dice si hay sesión (solo se mira el código: su texto puede traer parte de una clave)
        let mut command = background(&program.path);
        command.args(["login", "status"]);
        account.session = match quiet(command, Duration::from_secs(10)) {
            Some((0, _)) => Session::Yes,
            Some((1, _)) => Session::No,
            _ => Session::Unknown,
        };
    }
    if account.windows.is_empty() && account.session != Session::No && account.who.as_deref() != Some("api key") {
        codex_rollout(&mut account);
    }
    account
}

// habla con codex app-server por stdin y stdout (json por línea): initialize, account/read y account/rateLimits/read
fn codex_server(path: &Path) -> Option<(Option<Json>, Option<Json>)> {
    let mut child = background(path).arg("app-server").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let stdout = child.stdout.take()?;
    let (sender, lines) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let mut stdin = child.stdin.take()?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut results: [Option<Json>; 4] = [None, None, None, None];
    let mut send = |text: &str| writeln!(stdin, "{text}").and_then(|_| stdin.flush()).is_ok();
    let mut ok = send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"clientInfo\":{{\"name\":\"jotah\",\"title\":\"jotah\",\"version\":\"{}\"}}}}}}",
        env!("CARGO_PKG_VERSION")
    ));
    let mut asked = false;
    while ok && Instant::now() < deadline && (results[2].is_none() || results[3].is_none()) {
        let Ok(line) = lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) else { break };
        let Some(message) = Json::parse(&line) else { continue };
        let Some(id) = message.get("id").and_then(Json::num).map(|id| id as usize).filter(|id| (1..=3).contains(id)) else { continue };
        results[id] = Some(message.get("result").cloned().unwrap_or(Json::Null));
        if id == 1 && !asked {
            asked = true;
            ok = send("{\"jsonrpc\":\"2.0\",\"method\":\"initialized\"}")
                && send("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"account/read\",\"params\":{}}")
                && send("{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"account/rateLimits/read\",\"params\":{\"excludeResetCreditDetails\":true}}");
        }
    }
    drop(send);
    drop(stdin);
    // sin stdin, app-server termina solo; si no, se corta
    wait(&mut child, Duration::from_millis(1500));
    let [_, init, who, limits] = results;
    init?;
    Some((who, limits))
}

// lo último que codex anotó en sus sesiones: las líneas token_count traen rate_limits (y nada de la conversación)
fn codex_rollout(account: &mut Account) {
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    let mut stack = vec![codex_home().join("sessions")];
    let mut seen = 0;
    'walk: while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > 20_000 {
                break 'walk;
            }
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "jsonl") {
                files.push((meta.modified().unwrap_or(UNIX_EPOCH), path));
            }
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    // la sesión más nueva puede no tener todavía una línea de consumo: se prueba con las últimas cinco
    for (modified, path) in files.into_iter().take(5) {
        if rollout_limits(&path, modified, account) {
            return;
        }
    }
}

fn rollout_limits(path: &Path, modified: SystemTime, account: &mut Account) -> bool {
    use std::io::Seek;
    let Ok(mut file) = fs::File::open(path) else { return false };
    let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = length.saturating_sub(2 * 1024 * 1024);
    let mut bytes = Vec::new();
    if file.seek(io::SeekFrom::Start(start)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&bytes);
    for line in text.lines().rev().filter(|line| line.contains("\"token_count\"") && line.contains("\"rate_limits\"")) {
        let Some(limits) = Json::parse(line).and_then(|event| event.path(&["payload", "rate_limits"]).cloned()) else { continue };
        let mut windows = Vec::new();
        for key in ["primary", "secondary"] {
            let Some(window) = limits.get(key) else { continue };
            let (Some(used), Some(minutes)) = (window.get("used_percent").and_then(Json::num), window.get("window_minutes").and_then(Json::num)) else { continue };
            windows.push(Window { label: window_label(minutes), used, resets: window.get("resets_at").and_then(Json::num).map(|at| at as i64) });
        }
        if windows.is_empty() {
            continue;
        }
        account.windows = windows;
        if account.plan.is_none() {
            account.plan = limits.get("plan_type").and_then(Json::str).map(String::from);
        }
        account.fetched = modified.duration_since(UNIX_EPOCH).ok().map(|elapsed| elapsed.as_secs() as i64);
        return true;
    }
    false
}

// claude: auth status --json dice si hay sesión, la cuenta y el plan; el consumo es el que claude code deja guardado en .claude.json
fn claude_account(program: Option<&Program>) -> Account {
    let mut account = Account::new(Tool::Claude, program);
    // con una api key (u otra forma que no es la cuenta de claude.ai) no hay consumo de la suscripción que mostrar
    let mut subscription = true;
    if let Some(program) = program {
        let mut command = background(&program.path);
        command.args(["auth", "status", "--json"]);
        if let Some((code, output)) = quiet(command, Duration::from_secs(15)) {
            let status = Json::parse(output.trim());
            let logged = status.as_ref().and_then(|status| status.get("loggedIn")).and_then(Json::bool);
            // sin sesión contesta loggedIn: false; un código 1 sin json es un error (un claude viejo, por ejemplo), no que falte la sesión
            account.session = match (code, logged) {
                (0, Some(true)) | (0, None) => Session::Yes,
                (_, Some(false)) => Session::No,
                _ => Session::Unknown,
            };
            if let Some(status) = status.filter(|_| account.session == Session::Yes) {
                account.who = status.get("email").and_then(Json::str).map(String::from);
                account.plan = claude_plan(&status);
                if let Some(method) = status.get("authMethod").and_then(Json::str).filter(|method| *method != "claude.ai") {
                    subscription = false;
                    if account.who.is_none() {
                        account.who = Some(method.replace('_', " "));
                    }
                }
            }
        }
    }
    if subscription && account.session != Session::No {
        if let Some(saved) = fs::read_to_string(claude_json()).ok().and_then(|text| Json::parse(&text)) {
            let profile = saved.get("oauthAccount");
            if account.who.is_none() {
                account.who = profile.and_then(|profile| profile.get("emailAddress")).and_then(Json::str).map(String::from);
            }
            claude_usage(&saved, profile, &mut account);
        }
    }
    account
}

fn claude_plan(status: &Json) -> Option<String> {
    let tier = status.get("planTier").and_then(Json::str).filter(|tier| !tier.is_empty());
    let kind = status.get("subscriptionType").and_then(Json::str).filter(|kind| !kind.is_empty());
    tier.or(kind).map(|plan| plan.replace('_', " "))
}

fn claude_usage(saved: &Json, profile: Option<&Json>, account: &mut Account) {
    let Some(cache) = saved.get("cachedUsageUtilization") else { return };
    // si el caché es de otra cuenta, no sirve
    let owner = cache.get("accountUuid").and_then(Json::str);
    let current = profile.and_then(|profile| profile.get("accountUuid")).and_then(Json::str);
    if owner.is_some() && current.is_some() && owner != current {
        return;
    }
    let Some(usage) = cache.get("utilization") else { return };
    // limits[] es la lista nueva (se clasifica por kind); five_hour y seven_day, la de antes
    for limit in usage.get("limits").map(Json::list).unwrap_or(&[]) {
        let label = match limit.get("kind").and_then(Json::str) {
            Some("session") => "5 h",
            Some("weekly_all") => "semana",
            _ => continue,
        };
        let Some(used) = limit.get("percent_precise").and_then(Json::num).or_else(|| limit.get("percent").and_then(Json::num)) else { continue };
        if account.windows.iter().all(|window| window.label != label) {
            account.windows.push(Window { label: label.into(), used, resets: limit.get("resets_at").and_then(Json::str).and_then(parse_iso) });
        }
    }
    for (key, label) in [("five_hour", "5 h"), ("seven_day", "semana")] {
        let Some(window) = usage.get(key).filter(|window| matches!(window, Json::Object(_))) else { continue };
        let Some(used) = window.get("utilization_precise").and_then(Json::num).or_else(|| window.get("utilization").and_then(Json::num)) else { continue };
        if account.windows.iter().all(|existing| existing.label != label) {
            account.windows.push(Window { label: label.into(), used, resets: window.get("resets_at").and_then(Json::str).and_then(parse_iso) });
        }
    }
    account.windows.sort_by_key(|window| if window.label == "5 h" { 0 } else { 1 });
    account.fetched = cache.get("fetchedAtMs").and_then(Json::num).map(|ms| (ms / 1000.0) as i64);
}

// gemini: si hay sesión se ve sin abrir nada (el archivo de gemini cli o el llavero de antigravity); el consumo no queda guardado en la máquina
fn gemini_account(program: Option<&Program>) -> Account {
    let mut account = Account::new(Tool::Gemini, program);
    match program {
        // antigravity tiene su propio login, aparte del de gemini cli: se ve si hay sesión, pero no con qué cuenta
        Some(program) if is_agy(program) => account.session = agy_session(),
        Some(_) => {
            let home = gemini_home();
            account.session = gemini_cli_session(&home);
            if account.session == Session::Yes {
                account.who = fs::read_to_string(home.join("google_accounts.json"))
                    .ok()
                    .and_then(|text| Json::parse(&text))
                    .and_then(|json| json.get("active").and_then(Json::str).map(String::from));
            }
        }
        None => {}
    }
    if account.session == Session::Yes {
        account.note = Some("el consumo se ve adentro de gemini".into());
    }
    account
}

// gemini cli: hay sesión si existe su archivo (no se abre). si la guarda en el llavero o usa una clave de variables de entorno
// o de otro tipo de cuenta, desde afuera no se puede saber
fn gemini_cli_session(home: &Path) -> Session {
    if home.join("oauth_creds.json").is_file() {
        return Session::Yes;
    }
    let variables = [
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "GOOGLE_CLOUD_ACCESS_TOKEN",
        "GOOGLE_GENAI_USE_VERTEXAI",
        "GOOGLE_GEMINI_BASE_URL",
        "GEMINI_FORCE_ENCRYPTED_FILE_STORAGE",
        "GEMINI_CLI_USE_COMPUTE_ADC",
        "CLOUD_SHELL",
    ];
    let elsewhere = variables.iter().any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
        || home.join("gemini-credentials.json").exists()
        || home.join(".env").exists();
    let chosen = fs::read_to_string(home.join("settings.json"))
        .ok()
        .and_then(|text| Json::parse(&text))
        .and_then(|settings| settings.path(&["security", "auth", "selectedType"]).and_then(Json::str).map(String::from));
    if elsewhere || chosen.is_some_and(|kind| kind != "oauth-personal") {
        Session::Unknown
    } else {
        Session::No
    }
}

// antigravity guarda su sesión en el llavero; acá solo se pregunta si existe (sin -w ni -g, no se lee el secreto)
fn agy_session() -> Session {
    #[cfg(target_os = "macos")]
    {
        let mut command = background(&crate::sys::system("security"));
        command.args(["find-generic-password", "-s", "gemini", "-a", "antigravity"]);
        match quiet(command, Duration::from_secs(5)) {
            Some((0, _)) => Session::Yes,
            Some((44, _)) => Session::No,
            _ => Session::Unknown,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Session::Unknown
    }
}

// ---------- tiempo ----------

// 2026-12-10T20:20:00.345021+00:00 o ...Z, a segundos unix
pub fn parse_iso(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('T')?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let zone_at = rest.find(['Z', 'z', '+', '-']).unwrap_or(rest.len());
    let (time, zone) = rest.split_at(zone_at);
    let mut clock = time.split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next()?.parse().ok()?;
    let second: i64 = clock.next().unwrap_or("0").split('.').next()?.parse().ok()?;
    let offset = match zone {
        "" | "Z" | "z" => 0,
        zone => {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let digits = zone.get(1..)?;
            let (hours, minutes) = digits.split_once(':').unwrap_or((digits.get(..2)?, digits.get(2..).filter(|rest| !rest.is_empty()).unwrap_or("0")));
            sign * (hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60)
        }
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // días desde 1970 (algoritmo de howard hinnant)
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let year_of_era = y - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

// un lapso corto para leer: 45 min, 2 h 5 min, 3 d 4 h
pub fn span(seconds: i64) -> String {
    let seconds = seconds.max(0);
    match seconds {
        s if s < 60 => "menos de 1 min".into(),
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86_400 => match (s / 3600, s % 3600 / 60) {
            (hours, 0) => format!("{hours} h"),
            (hours, minutes) => format!("{hours} h {minutes} min"),
        },
        s => match (s / 86_400, s % 86_400 / 3600) {
            (days, 0) => format!("{days} d"),
            (days, hours) => format!("{days} d {hours} h"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso_dates() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2026-12-10T20:20:00.345021+00:00"), Some(1_796_934_000));
        assert_eq!(parse_iso("2026-12-10T17:20:00-03:00"), Some(1_796_934_000));
        assert_eq!(parse_iso("2000-02-29T12:00:00Z"), Some(951_825_600));
        assert_eq!(parse_iso("ayer"), None);
    }

    #[test]
    fn labels_and_spans() {
        assert_eq!(window_label(300.0), "5 h");
        assert_eq!(window_label(10080.0), "semana");
        assert_eq!(window_label(120.0), "2 h");
        assert_eq!(span(30), "menos de 1 min");
        assert_eq!(span(3 * 3600 + 5 * 60), "3 h 5 min");
        assert_eq!(span(2 * 86_400), "2 d");
    }

    #[test]
    fn reads_claude_cache() {
        let saved = Json::parse(
            r#"{"oauthAccount":{"accountUuid":"a"},"cachedUsageUtilization":{"fetchedAtMs":1796918666318,"accountUuid":"a","utilization":{
            "five_hour":{"utilization":14,"utilization_precise":13.7,"resets_at":"2026-12-10T20:20:00+00:00"},
            "seven_day":{"utilization":23,"resets_at":"2026-12-10T22:00:00Z"},
            "limits":[{"kind":"session","percent":14,"resets_at":"2026-12-10T20:20:00+00:00"},{"kind":"weekly_scoped","percent":90}]}}}"#,
        )
        .unwrap();
        let mut account = Account::new(Tool::Claude, None);
        claude_usage(&saved, saved.get("oauthAccount"), &mut account);
        let found: Vec<(String, f64)> = account.windows.iter().map(|window| (window.label.clone(), window.used)).collect();
        assert_eq!(found, vec![("5 h".to_string(), 14.0), ("semana".to_string(), 23.0)]);
        assert_eq!(account.fetched, Some(1_796_918_666));
        let mut other = Account::new(Tool::Claude, None);
        let stranger = Json::parse(r#"{"accountUuid":"b"}"#).unwrap();
        claude_usage(&saved, Some(&stranger), &mut other);
        assert!(other.windows.is_empty());
    }

    #[test]
    fn reads_gemini_cli_session() {
        let home = env::temp_dir().join(format!("jotah-gemini-test-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        // sin archivo de sesión no hay sesión, salvo que el entorno tenga una clave (entonces no se puede saber)
        assert!(matches!(gemini_cli_session(&home), Session::No | Session::Unknown));
        fs::write(home.join("settings.json"), r#"{"security":{"auth":{"selectedType":"vertex-ai"}}}"#).unwrap();
        assert_eq!(gemini_cli_session(&home), Session::Unknown);
        fs::write(home.join("oauth_creds.json"), "").unwrap();
        assert_eq!(gemini_cli_session(&home), Session::Yes);
        fs::remove_dir_all(&home).ok();
    }

    #[test]
    #[cfg(unix)]
    fn maps_exit_codes() {
        let status = |script: &str| Command::new("/bin/sh").args(["-c", script]).status().unwrap();
        assert_eq!(exit_code(status("exit 3")), 3);
        assert_eq!(exit_code(status("kill -TERM $$")), 143);
    }
}
