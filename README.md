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
- `jotah afk` (solo windows) a los 3 segundos tapa todas las pantallas con una capa casi transparente y un popup que pide la contraseña; sin `jotah pass` antes no arranca. `src/afk.ps1` va dentro del exe y se escribe junto a `pass.json` al correrlo. No es seguridad de verdad: Ctrl+Alt+Supr siempre puede cerrarla
- `jotah book` busca la carpeta `jotahbook` en esta computadora, escribe `jotahbook/book.html` con todos sus `.md` adentro y lo abre en google chrome (o el navegador por defecto si no hay chrome), en windows y en macos; sin servidor ni puertos, y el html también se puede abrir con doble clic (muestra lo que había la última vez que corrió `jotah book`). A la izquierda las carpetas y los `.md`, con un buscador que también mira dentro de los archivos, y a la derecha el archivo como markdown; abre en el día más reciente de `book`. Si `jotahbook` no está, lo dice en consola y no abre nada. Busca primero en la variable `JOTAHBOOK` (la ruta de la carpeta), después en la carpeta actual o una de sus padres si se llama `jotahbook`, y después `jotahbook` dentro de la carpeta actual, su padre, `~/Projects`, `~/projects`, `~/Proyectos`, `~/dev`, `~/code`, `~/repos`, `~/src`, `~/Documents/GitHub`, `~/Documents/Projects`, `~/source/repos`, `~/Desktop` y `~` (vale solo si tiene una carpeta `book` adentro). No mete archivos ocultos (`.git`, `.env`) ni nada que no sea `.md`
- `jotah update` baja e instala el último jotah: cada push a `main` lo compila en github actions (`.github/workflows/release.yml`) para windows, macos y linux y lo publica como release `build-<número>`; update baja el de esta plataforma con `curl` (viene con windows 10+ y macos) y corre `--install` con él, así que no hace falta rust. `jotah version` muestra el número de build. Desde el prompt, después hay que salir y volver a abrir jotah
- `version` muestra la versión de jotah
- los errores salen en rojo con una `X` y el porqué
- `clear` limpia la pantalla y `exit` (o `/bye`) sale; ctrl+c no cierra jotah

## código

- `src/main.rs`: el prompt y los comandos
- `src/book.rs`: `jotah book`: buscar `jotahbook` y escribir `book.html`
- `src/book.html`: el visor del book (va dentro del exe; `jotah book` le mete los `.md` y renderiza el markdown sin internet)
- `src/update.rs`: `jotah update`
- `src/local.rs`: buscar una carpeta de proyecto (`jotahbook`) en esta máquina
- `src/pass.rs`: `jotah pass` y la lectura de `pass.json`
- `src/crypto.rs`: sha-256, pbkdf2 y base64 a mano (`cargo test` los prueba con los vectores oficiales)
- `src/sys.rs`: consola de windows (ctrl+c, colores, leer sin mostrar) y bytes aleatorios
- `src/install.rs`: `--install` y `--uninstall`
- `src/afk.ps1`: la pantalla de afk
