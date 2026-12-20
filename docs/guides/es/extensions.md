# Las extensiones

[English](../en/extensions.md) · [Français](../fr/extensions.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Instalar

La pieza de puzle (o *Herramientas › Extensiones*) lista las extensiones instaladas, con sus permisos, un interruptor y un botón para quitarlas, y luego el catálogo que trae VYRON, instalado con un clic. *Instalar desde una carpeta…* toma un `extension.toml` y su `.wasm`.

En *En línea*, *Buscar en línea* lee el catálogo publicado con la web de VYRON, solo cuando haces clic: no se envía nada más que las peticiones de sus archivos. Ofrece lo que aún no está aquí; el catálogo está firmado por VYRON, y cada archivo se compara con el SHA-256 que da antes de instalar nada, y una extensión hecha para otra API dice que actualices VYRON o la extensión. Un catálogo propio: abre VYRON con `VYRON_CATALOG=https://…/index.json` (su firma se comprueba si la tiene).

Sus comandos están en la paleta; actúan sobre la selección o la palabra del cursor.

## Seguras por diseño

Cada extensión es un módulo WebAssembly en una caja de arena Wasmtime: sin archivos, sin red, sin reloj, sin procesos, solo lo que conceden sus permisos, pedidos antes de instalar. Se detiene si tarda demasiado o usa demasiada memoria. Se guarda una huella al instalarla: una extensión cambiada después en el disco se desactiva.

## Escribir una

El SDK de Rust está en `crates/vyron-extension-sdk`, sin dependencias; las extensiones de `extensions/` sirven de ejemplo (`scripts/build-extensions.sh` las construye). Una extensión es una carpeta con su `extension.toml`:

```toml
id = "nora.upper"
name = "Upper"
version = "1.0.0"
author = "Nora Petit"
api = "1.0"
permissions = ["editor.read", "editor.write"]

[[commands]]
id = "upper"
title = "To upper case"
titles = { fr = "En majuscules", es = "A mayúsculas" }
```

Sus permisos, solo los que necesita: `editor.read` (la selección, el documento, su ruta), `editor.write` (reemplazar la selección), `project.read` (leer los archivos del proyecto, nada fuera de él), `notify` (mostrar un mensaje). Luego su código, un crate `cdylib` que depende de `vyron-extension-sdk`:

```rust
use vyron_extension::{Context, Reply};

fn run(cx: Context) -> Reply {
    match cx.command.as_str() {
        "upper" => Reply::replace(cx.selection().to_uppercase()),
        _ => Reply::nothing(),
    }
}

vyron_extension::extension!(run);
```

```sh
cargo build --release --target wasm32-unknown-unknown
```

Copia el `.wasm` junto al manifiesto como `extension.wasm` y luego *Instalar desde una carpeta…* en VYRON. Lo que la extensión registra aparece en su tarjeta y en el panel *Salida*.

Las extensiones de `extensions/` se publican en el catálogo en línea con `cargo run -p vyron-extensions --example online-catalog -- site/public/catalog`, con la clave de las actualizaciones en `VYRON_UPDATE_KEY` para firmar el índice.

## La interfaz, API 1.0

Lo que el SDK escribe por ti, para quien escribe un módulo en otro lenguaje:

- el módulo exporta `memory`, `vyron_alloc(len) -> ptr` (el sitio de lo que VYRON envía), `vyron_run(ptr, len) -> i64` y `vyron_api() -> i32`, la versión para la que se hizo (mayor en los 16 bits altos, menor en los 16 bits bajos);
- `vyron_run` recibe el comando en JSON (`command`, `language`, `locale`, y con `editor.read`: `selection`, `text`, `path`) y responde en JSON (`replace_selection`, `notify`): su dirección en los 32 bits altos, su longitud en los 32 bits bajos, 0 para nada;
- solo puede importar de `vyron` `log(ptr, len)` y `read_file(ptr, len) -> i64`, que responde como `vyron_run`, o −1 sin el permiso, −2 si el archivo no existe, −3 si es demasiado grande;
- cada comando tiene una instancia nueva y como mucho un segundo de trabajo, 3 s en total, 64 MiB de memoria, 8 MiB respondidos o leídos, 200 líneas de registro.

## Compatibilidad

El manifiesto (`api = "1.0"`, 1.0 si falta) y el módulo (`vyron_api`) dicen la misma versión; VYRON la comprueba al instalar y en cada arranque, y la tarjeta la muestra, como en *1.0.0 · API 1.0*. Una extensión funciona cuando su versión mayor es la de VYRON y su versión menor no es posterior:

- una versión menor solo añade: un campo opcional, una nueva importación. Una extensión hecha para 1.0 funciona en todo VYRON de API 1.x;
- una versión mayor puede cambiar o quitar cualquier cosa: una extensión hecha para otra versión mayor se rechaza, y el mensaje dice qué actualizar, VYRON o la extensión, que se reconstruye con el SDK de esa versión.

`vyron = ">=0.1"`, opcional, limita además las versiones de VYRON con las que funciona.
