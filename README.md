# jotahcli

`jotah`, mi cli, en rust y sin dependencias: un solo `jotah.exe` de unos 400 kb que no necesita node

## instalar en windows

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

`jotah` abre el prompt: dice `Jotah CLI` y abajo `>`; cada línea es un comando de jotah, con o sin `jotah` delante (`afk` o `jotah afk`), y `jotah <comando>` corre uno y sale

- `jotah pass` pide la contraseña de afk dos veces sin mostrarla (y la actual, si ya había una) y guarda solo su hash (pbkdf2-sha256 con sal) en `%LOCALAPPDATA%\jotahcli\pass.json`; la contraseña nunca está en el repositorio, y para olvidarla basta con borrar ese archivo
- `jotah afk` (solo windows) a los 3 segundos tapa todas las pantallas con una capa casi transparente y un popup que pide la contraseña; sin `jotah pass` antes no arranca. `src/afk.ps1` va dentro del exe y se escribe junto a `pass.json` al correrlo. No es seguridad de verdad: Ctrl+Alt+Supr siempre puede cerrarla
- `version` muestra la versión de jotah y la de rust con la que se compiló (`build.rs` la toma de `rustc --version`)
- los errores salen en rojo con una `X` y el porqué
- `clear` limpia la pantalla y `exit` (o `/bye`) sale; ctrl+c no cierra jotah

## código

- `src/main.rs`: el prompt y los comandos
- `src/pass.rs`: `jotah pass` y la lectura de `pass.json`
- `src/crypto.rs`: sha-256, pbkdf2 y base64 a mano (`cargo test` los prueba con los vectores oficiales)
- `src/sys.rs`: consola de windows (ctrl+c, colores, leer sin mostrar) y bytes aleatorios
- `src/install.rs`: `--install` y `--uninstall`
- `src/afk.ps1`: la pantalla de afk
- `build.rs`: guarda la versión de rust para `version`
