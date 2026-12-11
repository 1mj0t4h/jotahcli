# jotahcli

`jotah`, mi cli, en rust y sin dependencias: un solo `jotah.exe` de unos 400 kb que no necesita node

## instalar en windows

sin rust, bajando el último de las releases (en powershell):

```
curl.exe -fL -o $env:TEMP\jotah.exe https://github.com/1mj0t4h/jotahcli/releases/latest/download/jotah-windows-x64.exe; & $env:TEMP\jotah.exe --install
```

con el `jotah.exe` ya compilado, desde la carpeta donde está:

```
.\jotah.exe --install
```

o compilándolo (necesita [rust](https://rustup.rs)):

```
git clone https://github.com/1mj0t4h/jotahcli
cd jotahcli
cargo build --release
.\target\release\jotah.exe --install
```

`--install` copia `jotah.exe` a `%APPDATA%\npm` (ya está en el path y no pide admin), borra los lanzadores del jotah de node (`jotah.cmd`, `jotah.ps1` y `jotah`) y, si existen, cambia el acceso del menú inicio (el que se ancla a la barra de tareas) y el perfil `jotah` de windows terminal para que abran este, con el mismo ícono. `--uninstall` lo quita. En macos o linux se instala en `~/.local/bin`

## usar

`jotah` abre el prompt: dice `jotah cli` en letras grandes y abajo `>`; cada línea es un comando de jotah, con o sin `jotah` delante (`afk` o `jotah afk`), y `jotah <comando>` corre uno y sale desde cualquier terminal, como `npm` o `ng` (`jotah version`, `jotah pass`)

- `jotah pass` pide la contraseña de afk dos veces sin mostrarla (y la actual, si ya había una) y guarda solo su hash (pbkdf2-sha256 con sal) en `%LOCALAPPDATA%\jotahcli\pass.json`; la contraseña nunca está en el repositorio, y para olvidarla basta con borrar ese archivo
- `jotah afk` (windows y macos) a los 3 segundos tapa todas las pantallas con una capa casi transparente y un popup que pide la contraseña; sin `jotah pass` antes no arranca. en macos muestra una capa sobre todas las pantallas y pide la misma clave; los atajos y herramientas del sistema pueden cerrarla. `src/afk.ps1` va dentro del exe y se escribe junto a `pass.json` al correrlo. No es seguridad de verdad: Ctrl+Alt+Supr siempre puede cerrarla
- `jotah book` busca la carpeta `jotahbook` en esta computadora y abre su viewer en google chrome (o el navegador por defecto si no hay chrome), en windows y en macos: corre `node viewer/preview.mjs` desde `jotahbook` (lo mismo que `npm run local` ahí), que lo sirve en `http://localhost:8080`, y ctrl+c lo cierra. Si ya estaba abierto, solo abre la pestaña. El viewer y las notas viven en `jotahbook`, que es privado: este repo no tiene nada de eso. Si `jotahbook` no está, lo dice en consola y no abre nada. Busca primero en la variable `JOTAHBOOK` (la ruta de la carpeta), después en la carpeta actual o una de sus padres si se llama `jotahbook`, y después `jotahbook` dentro de la carpeta actual, su padre, `~/Projects`, `~/projects`, `~/Proyectos`, `~/dev`, `~/code`, `~/repos`, `~/src`, `~/Documents/GitHub`, `~/Documents/Projects`, `~/source/repos`, `~/Desktop` y `~` (vale solo si tiene una carpeta `book` adentro). Necesita [node](https://nodejs.org)
- `jotah update` deja todo en lo último: si `jotahbook` está en esta computadora (se busca igual que en `jotah book`), le hace `git pull`; sin `jotahbook` no baja nada de eso. Después baja el último jotah: cada push a `main` lo compila en github actions (`.github/workflows/release.yml`) para windows, macos y linux y lo publica como release `build-<número>`; update baja el de esta plataforma con `curl` (viene con windows 10+ y macos) y corre `--install` con él, así que no hace falta rust. `jotah version` muestra el número de build. Desde el prompt, después hay que salir y volver a abrir jotah. El exe de windows lleva datos de versión (`res/jotah.rc`, que `build.rs` pasa al linker en el workflow)
- `version` muestra la versión de jotah
- `jotah code [carpeta]` (windows y macos) pone jotah a pantalla completa, como claude code. Sin carpeta abre tu carpeta de proyectos, con elegida la carpeta donde estabas: la primera que haya en tu home de `projects`, `proyectos`, `dev`, `code`, `repos`, `src`, `Documents/GitHub`, `Documents/Projects` o `source/repos` (en macos no busca en `Documents`, para que el sistema no pida permiso); si no hay ninguna, tu home. `jotah code .` abre la carpeta actual. arriba muestra las cuentas de codex, claude y gemini: si hay sesión, la cuenta, el plan y el consumo de las ventanas de 5 h y de la semana, con cuándo vuelven a cero. al medio están las carpetas de donde estás: ↑↓ para elegir, enter o → para entrar, ← para subir, y al escribir queda elegida la carpeta que empieza así (o que lo tiene, desde 3 letras); una carpeta con espacios se abre escribiendo su nombre entero, aunque empiece como un comando. abajo hay una línea para escribir: `claude`, `codex` o `gemini` abren esa herramienta en esta carpeta y al salir vuelve a jotah code; también `login` y `logout`, `cd`, los demás comandos de jotah, `?` para la ayuda y `esc` o `exit` para salir. Las cuentas se leen al abrir, al volver de una herramienta, cada 5 minutos y con ctrl+r. Se adapta al tamaño de la terminal (en una muy chica queda al menos la línea para escribir) y los nombres de carpeta con caracteres de control se muestran con `?`
- `jotah codex`, `jotah claude` y `jotah gemini` abren esa herramienta en la carpeta actual con tu sesión; lo que sigue se le pasa tal cual (`jotah codex exec "arregla el test"`). Busca el programa en el path y donde lo dejan sus instaladores. Si claude no está instalado aparte, usa el que trae la extensión de vscode. `gemini` abre antigravity (`agy`), que desde junio de 2026 es la herramienta de google para cuentas personales, o `gemini` si no está
- `jotah login codex|claude|gemini` usa el login oficial de cada herramienta (en el navegador) y `jotah logout codex|claude|gemini` cierra la sesión en esta máquina; si la herramienta no está instalada, dice cómo instalarla. `jotah logout gemini` cierra la sesión de gemini cli (borra su archivo, como `/auth logout`); la de antigravity no se puede cerrar desde afuera: se cierra adentro de antigravity
- seguridad de las cuentas: jotah no pide contraseñas y no usa, no guarda, no muestra ni manda tokens o claves de codex, claude o gemini. El login lo hace cada herramienta con su comando oficial y la sesión queda donde la guarda siempre (el llavero del sistema o su carpeta), igual que al usarla directo. Para mostrar las cuentas, jotah toma solo lo que no es secreto: de codex, la cuenta y el consumo que contesta su `app-server` (el token lo maneja codex adentro) o, si no contesta, las líneas de consumo de sus últimas sesiones; de claude, lo que dice `claude auth status` y el consumo que claude code deja en `~/.claude.json`; de gemini cli, si existe su archivo de sesión (sin abrirlo) y la cuenta de `google_accounts.json`; de antigravity, en macos, si el llavero tiene su sesión (sin leerla). Esos programas corren en tu carpeta personal y no en la que estás mirando, así una carpeta bajada de internet no puede meter los suyos; en windows, un `.cmd` de npm se abre sin buscar programas en la carpeta actual. Este repo no tiene ningún dato de login
- los errores salen en rojo con una `X` y el porqué
- `clear` limpia la pantalla y `exit` (o `/bye`) sale; ctrl+c no cierra jotah

## código

- `src/main.rs`: el prompt y los comandos
- `src/code.rs`: `jotah code`, la pantalla
- `src/ai.rs`: codex, claude y gemini: buscarlas, abrirlas, login y lo que se muestra de cada cuenta
- `src/term.rs`: la terminal en modo crudo (teclas y tamaño) en macos, linux y windows
- `src/json.rs`: un lector de json chico, para lo que dejan esas herramientas
- `src/book.rs`: `jotah book`: buscar `jotahbook` y abrir su viewer
- `src/update.rs`: `jotah update`
- `src/local.rs`: buscar una carpeta de proyecto (`jotahbook`) en esta máquina
- `src/pass.rs`: `jotah pass` y la lectura de `pass.json`
- `src/crypto.rs`: sha-256, pbkdf2 y base64 a mano (`cargo test` los prueba con los vectores oficiales)
- `src/sys.rs`: consola de windows (ctrl+c, colores, leer sin mostrar) y bytes aleatorios
- `src/install.rs`: `--install` y `--uninstall`
- `src/afk.ps1`: la pantalla de afk
