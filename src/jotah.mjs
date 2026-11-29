#!/usr/bin/env node
// jotah: mi cli; abre un prompt (>) donde cada línea es un comando de jotah, con o sin la palabra jotah delante (afk o jotah afk)
// jotah <comando> corre uno y sale
// comandos: afk (bloquea la pantalla hasta la contraseña, windows) y pass (pide la contraseña de afk y guarda su hash en esta máquina)
// en el prompt también: clear y exit (o /bye); ctrl+c borra la línea pero no cierra jotah, y las flechas recorren el historial (~/.jotah_history)
// node src/jotah.mjs --install crea el comando jotah sin permisos de admin (en windows jotah.cmd, jotah.ps1 y jotah para git bash en %APPDATA%\npm, que está en el path; en macos o linux un jotah en una carpeta del path), pisando los del jotah viejo, y --uninstall lo quita
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { passFile, readPass, setPass } from "./pass.mjs";
import { pasteWithCtrlV } from "./terminal.mjs";

const scriptFile = fileURLToPath(import.meta.url);
const sourceDirectory = path.dirname(scriptFile);
const historyFile = path.join(os.homedir(), ".jotah_history");
const WINDOWS = process.platform === "win32";
const EXIT = new Set(["exit", "quit", "salir", "q", "/bye", "/exit"]);
const CLEAR = new Set(["clear", "cls"]);

const tty = process.stdout.isTTY;
const paint = (code, text) => (tty ? `\x1b[${code}m${text}\x1b[0m` : text);
const dim = (text) => paint("2", text);
const accent = (text) => paint("32", text);
const PROMPT = `${accent(">")} `;

function afk(args) {
  if (!WINDOWS) {
    console.error("afk solo funciona en windows");
    return Promise.resolve(1);
  }
  if (!readPass()) {
    console.error("todavía no hay contraseña: corre jotah pass primero");
    return Promise.resolve(1);
  }
  const script = path.join(sourceDirectory, "afk.ps1");
  return run("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, "-PassFile", passFile(), ...args]);
}

const COMMANDS = {
  afk,
  pass: () => setPass()
};

function run(command, args) {
  return new Promise((resolve) => {
    const child = spawn(command, args, { stdio: "inherit" });
    child.on("error", (error) => {
      console.error(error.message);
      resolve(1);
    });
    child.on("exit", (code, signal) => resolve(code ?? (signal ? 1 : 0)));
  });
}

async function execute(tokens) {
  if (tokens[0]?.toLowerCase() === "jotah") tokens = tokens.slice(1);
  if (!tokens.length) return 0;
  const [name, ...args] = tokens;
  const lower = name.toLowerCase();
  if (CLEAR.has(lower)) {
    console.clear();
    return 0;
  }
  const command = COMMANDS[lower];
  if (!command) {
    console.error(`${name} no es un comando de jotah`);
    return 1;
  }
  return command(args);
}

const tokenize = (line) => line.trim().split(/\s+/).filter(Boolean);

function loadHistory() {
  try {
    return fs.readFileSync(historyFile, "utf8").split(/\r?\n/).filter(Boolean).slice(0, 200);
  } catch {
    return [];
  }
}

function saveHistory(history) {
  try {
    fs.writeFileSync(historyFile, history.slice(0, 200).join("\n"));
  } catch {}
}

function completer(line) {
  const prefix = /^jotah\s+/i.test(line) ? line.match(/^jotah\s+/i)[0] : "";
  const word = line.slice(prefix.length);
  if (/\s/.test(word)) return [[], line];
  const names = [...Object.keys(COMMANDS), "clear", "exit"];
  const hits = names.filter((name) => name.startsWith(word));
  return [(hits.length ? hits : names).map((name) => prefix + name), line];
}

// pide una línea y cierra el readline antes de devolverla: el comando que se corre después recibe la terminal entera (la contraseña de pass)
function promptLine(history) {
  return new Promise((resolve) => {
    const prompt = readline.createInterface({
      input: process.stdin,
      output: process.stdout,
      terminal: true,
      history,
      historySize: 200,
      removeHistoryDuplicates: true,
      completer
    });
    let done = false;
    const finish = (value) => {
      if (done) return;
      done = true;
      const updated = [...prompt.history];
      prompt.close();
      resolve({ value, history: updated });
    };
    pasteWithCtrlV(prompt);
    prompt.on("line", (line) => finish(line));
    prompt.on("close", () => finish(null));
    // ctrl+c no cierra jotah: borra lo escrito y, con la línea vacía, recuerda cómo salir
    prompt.on("SIGINT", () => {
      const empty = !prompt.line;
      process.stdout.write(empty ? `\n${dim("(para salir escribe exit)")}\n` : "\n");
      finish("");
    });
    prompt.setPrompt(PROMPT);
    prompt.prompt();
  });
}

async function repl() {
  process.title = "jotah";
  if (tty) console.log(`${accent("Jotah CLI")}\n`);
  // ctrl+c mientras corre un comando lo corta solo a él, jotah sigue
  process.on("SIGINT", () => {});
  if (!process.stdin.isTTY) {
    // con la entrada por un pipe (pruebas) corre las líneas en orden
    for (const line of fs.readFileSync(0, "utf8").split(/\r?\n/)) {
      if (EXIT.has(line.trim().toLowerCase())) break;
      const code = await execute(tokenize(line));
      if (code) console.log(dim(`(salió con código ${code})`));
    }
    return;
  }
  let history = loadHistory();
  for (;;) {
    const { value, history: updated } = await promptLine(history);
    history = updated;
    saveHistory(history);
    if (value === null || EXIT.has(value.trim().toLowerCase())) break;
    const code = await execute(tokenize(value));
    if (code) console.log(dim(`(salió con código ${code})`));
  }
  // suelta la entrada para que el proceso termine (y la ventana se cierre)
  process.stdin.pause();
  process.stdin.unref?.();
}

function binDirectory() {
  const entries = (process.env.PATH || "").split(path.delimiter).filter(Boolean).map((entry) => path.resolve(entry));
  const inPath = (directory) => entries.some((entry) => (WINDOWS ? entry.toLowerCase() === path.resolve(directory).toLowerCase() : entry === path.resolve(directory)));
  const candidates = WINDOWS
    ? [path.join(process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming"), "npm")]
    : [path.join(os.homedir(), ".local", "bin"), "/opt/homebrew/bin", "/usr/local/bin"];
  const writable = (directory) => {
    try {
      fs.mkdirSync(directory, { recursive: true });
      fs.accessSync(directory, fs.constants.W_OK);
      return true;
    } catch {
      return false;
    }
  };
  const directory = candidates.find((candidate) => inPath(candidate) && writable(candidate)) || candidates[0];
  return { directory, inPath: inPath(directory) };
}

function shims() {
  const unixPath = scriptFile.split(path.sep).join("/");
  const sh = `#!/bin/sh\n# jotah: lanzador de ${unixPath}\nexec node "${unixPath}" "$@"\n`;
  if (!WINDOWS) return { jotah: sh };
  return {
    "jotah.cmd": `@echo off\r\nrem jotah: lanzador de ${scriptFile}\r\nnode "${scriptFile}" %*\r\n`,
    "jotah.ps1": `# jotah: lanzador de ${scriptFile}\r\n& node "${scriptFile}" @args\r\nexit $LASTEXITCODE\r\n`,
    jotah: sh
  };
}

// pisa los lanzadores de una instalación anterior de jotah (llevan "jotah: lanzador"), pero nunca otro archivo con el mismo nombre
function install() {
  const { directory, inPath } = binDirectory();
  fs.mkdirSync(directory, { recursive: true });
  for (const [name, content] of Object.entries(shims())) {
    const target = path.join(directory, name);
    if (fs.existsSync(target) && !fs.readFileSync(target, "utf8").includes("jotah: lanzador")) {
      throw new Error(`${target} ya existe y no es de jotah; no lo piso`);
    }
    fs.writeFileSync(target, content, { mode: 0o755 });
    console.log(`creado ${target}`);
  }
  if (!inPath) {
    console.log(WINDOWS
      ? `\n${directory} no está en el path: [Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";${directory}", "User") y abre otra terminal`
      : `\n${directory} no está en el path: agrega export PATH="${directory}:$PATH" a ~/.zshrc y abre otra terminal`);
  } else {
    console.log("\nlisto: escribe jotah en cualquier terminal");
  }
  if (WINDOWS) repointWindowsApp();
}

// el jotah viejo dejaba un acceso en el menú inicio (el que se ancla a la barra de tareas) y un perfil de windows terminal apuntando a su carpeta
// si existen, se cambian para que abran este jotah; el ícono queda como estaba
function repointWindowsApp() {
  const local = process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local");
  const roaming = process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
  const shortcut = path.join(roaming, "Microsoft", "Windows", "Start Menu", "Programs", "jotah.lnk");
  const fragment = path.join(local, "Microsoft", "Windows Terminal", "Fragments", "jotah", "jotah.json");
  const command = `"${process.execPath}" "${scriptFile}"`;
  const home = path.dirname(sourceDirectory);
  if (fs.existsSync(shortcut)) {
    const ps = (text) => `'${text.replace(/'/g, "''")}'`;
    const script = `$ErrorActionPreference = 'Stop'; $link = (New-Object -ComObject WScript.Shell).CreateShortcut(${ps(shortcut)}); $link.Arguments = ${ps(command)}; $link.WorkingDirectory = ${ps(home)}; $link.Save()`;
    const result = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], { encoding: "utf8", windowsHide: true });
    console.log(result.status === 0 ? `actualizado ${shortcut}` : `no pude actualizar ${shortcut}: ${(result.stderr || result.stdout || "").trim()}`);
  }
  if (fs.existsSync(fragment)) {
    try {
      const data = JSON.parse(fs.readFileSync(fragment, "utf8"));
      for (const profile of data.profiles || []) {
        profile.commandline = command;
        profile.startingDirectory = home;
      }
      fs.writeFileSync(fragment, JSON.stringify(data, null, 2));
      console.log(`actualizado ${fragment}`);
    } catch (error) {
      console.log(`no pude actualizar ${fragment}: ${error.message}`);
    }
  }
}

function uninstall() {
  const { directory } = binDirectory();
  for (const name of Object.keys(shims())) {
    const target = path.join(directory, name);
    if (fs.existsSync(target) && fs.readFileSync(target, "utf8").includes("jotah: lanzador")) {
      fs.rmSync(target);
      console.log(`borrado ${target}`);
    }
  }
}

try {
  const argv = process.argv.slice(2);
  if (argv[0] === "--install") install();
  else if (argv[0] === "--uninstall") uninstall();
  else if (argv.length) process.exitCode = await execute(argv);
  else await repl();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
