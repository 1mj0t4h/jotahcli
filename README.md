# jotahcli

`jotah`, mi cli, sin dependencias (solo node 18 o más nuevo)

## instalar

```sh
git clone https://github.com/1mj0t4h/jotahcli
cd jotahcli
node src/jotah.mjs --install
```

`--install` crea el comando `jotah` sin permisos de admin (en windows `jotah.cmd`, `jotah.ps1` y `jotah` en `%APPDATA%\npm`) y `--uninstall` lo quita. Si antes estaba instalado el jotah viejo, `--install` pisa sus lanzadores y cambia su acceso del menú inicio y su perfil de windows terminal para que abran este (no vuelvas a correr `--install` desde el repo viejo, porque los vuelve a apuntar allá)

## usar

`jotah` abre el prompt: dice `Jotah CLI` y abajo `>`; cada línea es un comando de jotah, con o sin `jotah` delante (`afk` o `jotah afk`), y `jotah <comando>` corre uno y sale

- `jotah pass` pide la contraseña de afk dos veces (y la actual, si ya había una) y guarda solo su hash (pbkdf2-sha256 con sal) en `%LOCALAPPDATA%\jotahcli\pass.json`; la contraseña nunca está en el repositorio, y para olvidarla basta con borrar ese archivo
- `jotah afk` (solo windows) a los 3 segundos tapa todas las pantallas con una capa casi transparente y un popup que pide la contraseña; sin `jotah pass` antes no arranca. No es seguridad de verdad: Ctrl+Alt+Supr siempre puede cerrarla
- `clear` limpia la pantalla y `exit` (o `/bye`) sale; ctrl+c solo borra la línea
