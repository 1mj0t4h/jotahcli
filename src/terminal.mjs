// ayudas de terminal de jotah
// ctrl+v: la consola de windows (conhost), con node en modo raw, a veces le pasa ctrl+v a la app como una tecla en vez de pegar; cuando llega esa tecla se lee el portapapeles y se escribe en el readline como si se hubiera tipeado
// en windows terminal o cuando la consola pega sola, la tecla no llega y esto no hace nada, así que no pega dos veces
import { execFileSync } from "node:child_process";

export function readClipboard() {
  if (process.platform === "win32") {
    return execFileSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-Clipboard -Raw"], { encoding: "utf8", windowsHide: true });
  }
  if (process.platform === "darwin") return execFileSync("pbpaste", { encoding: "utf8" });
  return execFileSync("sh", ["-c", "wl-paste 2>/dev/null || xclip -selection clipboard -o"], { encoding: "utf8" });
}

// pega solo la primera línea con texto (es un comando)
export function pasteWithCtrlV(prompt) {
  const input = prompt.input || process.stdin;
  const onKeypress = (_text, key) => {
    if (!key || !key.ctrl || key.meta || key.name !== "v") return;
    let text = "";
    try {
      text = readClipboard();
    } catch {
      return;
    }
    text = (text || "").replace(/^﻿/, "").replace(/\r\n?/g, "\n");
    text = text.split("\n").map((line) => line.trim()).find(Boolean) || "";
    if (text) prompt.write(text);
  };
  input.on("keypress", onKeypress);
  prompt.once("close", () => input.removeListener("keypress", onKeypress));
}

// lee una línea sin mostrarla (un * por letra); devuelve null si se cancela con ctrl+c o esc
export function readSecret(label) {
  const input = process.stdin;
  const output = process.stdout;
  if (!input.isTTY) return Promise.reject(new Error("pass necesita una terminal para escribir la contraseña"));
  return new Promise((resolve) => {
    let value = "";
    output.write(label);
    input.setRawMode(true);
    input.resume();
    input.setEncoding("utf8");
    const finish = (result) => {
      input.removeListener("data", onData);
      input.setRawMode(false);
      input.pause();
      output.write("\n");
      resolve(result);
    };
    const onData = (chunk) => {
      for (const char of chunk) {
        if (char === "\r" || char === "\n") return finish(value);
        if (char === "\u0003" || char === "\u001b") return finish(null);
        if (char === "\u007f" || char === "\b") {
          if (value) {
            value = [...value].slice(0, -1).join("");
            output.write("\b \b");
          }
          continue;
        }
        if (char < " ") continue;
        value += char;
        output.write("*");
      }
    };
    input.on("data", onData);
  });
}
