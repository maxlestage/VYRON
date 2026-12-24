# Las extensiones

[English](../en/extensions.md) · [Français](../fr/extensions.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Instalar

La pieza de puzle (o *Herramientas › Extensiones*) lista las extensiones instaladas, con sus permisos, un interruptor y un botón para quitarlas, y luego el catálogo que trae VYRON, instalado con un clic. *Instalar desde una carpeta…* toma un `extension.toml` y su `.wasm`, o su `main.ry`.

En *En línea*, *Buscar en línea* lee el catálogo publicado con la web de VYRON, solo cuando haces clic: no se envía nada más que las peticiones de sus archivos. Ofrece lo que aún no está aquí; el catálogo está firmado por VYRON, y cada archivo se compara con el SHA-256 que da antes de instalar nada, y una extensión hecha para otra API dice que actualices VYRON o la extensión. Un catálogo propio: abre VYRON con `VYRON_CATALOG=https://…/index.json` (su firma se comprueba si la tiene).

Sus comandos están en la paleta; actúan sobre la selección o la palabra del cursor.

## Seguras por diseño

Cada extensión se ejecuta en WebAssembly en una caja de arena Wasmtime: sin archivos, sin red, sin reloj, sin procesos, solo lo que conceden sus permisos, pedidos antes de instalar. Se detiene si tarda demasiado o usa demasiada memoria. Se guarda una huella al instalarla: una extensión cambiada después en el disco se desactiva.

## Escribir una

En Rust, como aquí, o [en Rythme](#escribir-una-en-rythme), donde no hay nada que construir. El SDK de Rust está en `crates/vyron-extension-sdk`, sin dependencias; las extensiones de `extensions/` sirven de ejemplo (`scripts/build-extensions.sh` las construye). Una extensión es una carpeta con su `extension.toml`:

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

## Escribir una en Rythme

[Rythme](https://maxlestage.github.io/Rythme/) es un lenguaje pequeño, del autor de VYRON. La extensión es una carpeta con dos archivos, sin nada que construir: VYRON ejecuta el programa tal como está escrito. Su `extension.toml` dice `api = "1.1"` y `main = "main.ry"`:

```toml
id = "nora.words"
name = "Words"
version = "1.0.0"
author = "Nora Petit"
api = "1.1"
main = "main.ry"
permissions = ["editor.read", "editor.write", "notify"]

[[commands]]
id = "capitals"
title = "A capital to each word"
titles = { fr = "Une majuscule à chaque mot", es = "Mayúscula en cada palabra" }

[[commands]]
id = "count"
title = "Count the words"
titles = { fr = "Compter les mots", es = "Contar las palabras" }
```

Y su `main.ry`:

```rythme
fn capitals(line) = words(line) |> map(capitalize) |> join(" ")

fn run(cx) = match cx.command
  "count" -> {notify: "{len(words(cx.selection))} palabras"}
  _ -> capitals(cx.selection)
end

test "a capital to each word" = assert_eq(capitals("nora petit") "Nora Petit")
```

VYRON llama a `run(cx)`. `cx` tiene los textos `command`, `language`, `locale`, `selection`, `text` y `path`, vacíos sin el permiso, y `cx.file("notes.txt")`, un archivo del proyecto (`Ok(texto)` o `Err(razón)`). `run` da un texto, que se pone en lugar de la selección; o un registro con `replace`, `notify` o los dos; o `()` para nada. En los dos, `Ok(texto)` y `Some(texto)` valen su texto, `None` nada, y `Err("razón")` no cambia nada y muestra por qué.

- Un error se dice con su línea, como `main.ry:4:3`: al instalar cuando el programa no se puede leer o un nombre no existe, si no cuando se ejecuta el comando. Lo que muestra el programa, y el código alrededor de un error, están en su tarjeta y en el panel *Salida*. Los errores del lenguaje están en inglés.
- Con Rythme instalado, `rythme check main.ry` encuentra los errores antes que VYRON, y `rythme test main.ry` ejecuta sus pruebas; ahí, `cx` es un registro que escribes tú, con `file: fn(path) = Ok("texto")` cuando `run` lee un archivo.
- Una función puede llamarse a sí misma hasta 600 niveles como mucho, y `rythme test` permite más: para un nivel por línea de un texto largo, usa `map`, `fold` o un bucle.
- Tiene los límites y los permisos de cualquier otra: sin red, sin reloj (`time()` vale 0, `sleep` se rechaza), sin archivos salvo por `cx.file`, un solo archivo de código. El primer comando de una sesión espera unos dos segundos, mientras VYRON prepara el lenguaje, y VYRON ocupa después unos 50 MB más; una sesión que no ejecuta ninguna no paga nada.

`extensions/lists` está escrita así.

## La interfaz, API 1.1

Lo que el SDK escribe por ti, para quien escribe un módulo en otro lenguaje:

- el módulo exporta `memory`, `vyron_alloc(len) -> ptr` (el sitio de lo que VYRON envía), `vyron_run(ptr, len) -> i64` y `vyron_api() -> i32`, la versión para la que se hizo (mayor en los 16 bits altos, menor en los 16 bits bajos);
- `vyron_run` recibe el comando en JSON (`command`, `language`, `locale`, y con `editor.read`: `selection`, `text`, `path`) y responde en JSON (`replace_selection`, `notify`): su dirección en los 32 bits altos, su longitud en los 32 bits bajos, 0 para nada;
- solo puede importar de `vyron` `log(ptr, len)` y `read_file(ptr, len) -> i64`, que responde como `vyron_run`, o −1 sin el permiso, −2 si el archivo no existe, −3 si es demasiado grande;
- cada comando, en Rythme también, tiene una instancia nueva y como mucho una décima de segundo de trabajo, más o menos, 3 s en total, 64 MiB de memoria, 8 MiB respondidos o leídos, 200 líneas de registro.

## Compatibilidad

La API 1.1 añadió las extensiones en Rythme, y nada para un módulo: el SDK escribe para 1.0. El manifiesto (`api = "1.0"`, 1.0 si falta) y el módulo (`vyron_api`) dicen la misma versión; VYRON la comprueba al instalar y en cada arranque, y la tarjeta la muestra, como en *1.0.0 · API 1.0*. Una extensión funciona cuando su versión mayor es la de VYRON y su versión menor no es posterior:

- una versión menor solo añade: un campo opcional, una nueva importación. Una extensión hecha para 1.0 funciona en todo VYRON de API 1.x;
- una versión mayor puede cambiar o quitar cualquier cosa: una extensión hecha para otra versión mayor se rechaza, y el mensaje dice qué actualizar, VYRON o la extensión, que se reconstruye con el SDK de esa versión.

`vyron = ">=0.1"`, opcional, limita además las versiones de VYRON con las que funciona.
