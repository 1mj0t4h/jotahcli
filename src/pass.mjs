// la contraseña de afk: nunca está en el código, la pone cada máquina con jotah pass
// se guarda solo su hash (pbkdf2-sha256 con sal aleatoria) en %LOCALAPPDATA%\jotahcli\pass.json en windows, o ~/.config/jotahcli/pass.json en macos y linux
// afk.ps1 lee ese archivo y compara con el mismo cálculo; para olvidar la contraseña basta con borrar el archivo
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { readSecret } from "./terminal.mjs";

const ITERATIONS = 210000;
const KEY_LENGTH = 32;

export function passFile() {
  const base = process.platform === "win32"
    ? process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local")
    : process.env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config");
  return path.join(base, "jotahcli", "pass.json");
}

export function readPass() {
  try {
    const record = JSON.parse(fs.readFileSync(passFile(), "utf8"));
    if (record.algorithm !== "pbkdf2-sha256" || !record.salt || !record.hash || !(record.iterations > 0)) return null;
    return record;
  } catch {
    return null;
  }
}

function derive(password, salt, iterations) {
  return crypto.pbkdf2Sync(password, salt, iterations, KEY_LENGTH, "sha256");
}

function matches(password, record) {
  const expected = Buffer.from(record.hash, "base64");
  const actual = derive(password, Buffer.from(record.salt, "base64"), record.iterations);
  return expected.length === actual.length && crypto.timingSafeEqual(expected, actual);
}

function save(password) {
  const salt = crypto.randomBytes(16);
  const record = {
    algorithm: "pbkdf2-sha256",
    iterations: ITERATIONS,
    salt: salt.toString("base64"),
    hash: derive(password, salt, ITERATIONS).toString("base64")
  };
  const file = passFile();
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(record, null, 2), { mode: 0o600 });
  return file;
}

// jotah pass: si ya hay una, pide la actual; después la nueva dos veces
export async function setPass() {
  const current = readPass();
  if (current) {
    const old = await readSecret("contraseña actual: ");
    if (old === null) return cancelled();
    if (!matches(old, current)) {
      console.error(`no es la contraseña actual (si la olvidaste, borra ${passFile()} y corre pass de nuevo)`);
      return 1;
    }
  }
  const first = await readSecret("nueva contraseña: ");
  if (first === null) return cancelled();
  if (!first.length) {
    console.error("la contraseña no puede estar vacía");
    return 1;
  }
  const second = await readSecret("repítela: ");
  if (second === null) return cancelled();
  if (first !== second) {
    console.error("no coinciden; no se cambió nada");
    return 1;
  }
  const file = save(first);
  console.log(`listo: contraseña guardada (solo su hash) en ${file}`);
  return 0;
}

function cancelled() {
  console.log("cancelado; no se cambió nada");
  return 1;
}
