# Escribir una extensión

[English](../en/write-an-extension.md) · [Français](../fr/write-an-extension.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Para empezar: [Tu primera extensión](first-extension.md). Para instalarlas y ajustarlas: [Las extensiones](extensions.md).

## En Rust

En Rust, como aquí, o [en Rythme](#en-rythme), donde no hay nada que construir. El SDK de Rust está en `crates/vyron-extension-sdk`, sin dependencias; las extensiones de `extensions/` sirven de ejemplo (`scripts/build-extensions.sh` las construye). Una extensión es una carpeta con su `extension.toml`:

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

Sus permisos, solo los que necesita: `editor.read` (la selección, el documento, su ruta), `editor.write` (reemplazar la selección), `project.read` (leer los archivos del proyecto, nada fuera de él, ni lo que guarda secretos, como `.env` o `.git`), `notify` (mostrar un mensaje), `storage` ([guardar datos](#guardar-datos)), `on.open` y `on.save` ([ejecutarse sola](#ejecutarse-sola)), `panel` ([mostrar un panel](extension-panels.md)), `service` ([una dirección](extension-services.md)). Luego su código, un crate `cdylib` que depende de `vyron-extension-sdk`:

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

Constrúyela con `cargo build --release --target wasm32-unknown-unknown`, copia el `.wasm` junto al manifiesto como `extension.wasm` y luego *Instalar desde una carpeta…* en VYRON. Lo que la extensión registra aparece en su tarjeta y en el panel *Salida*.

Las extensiones de `extensions/` se publican en el catálogo en línea con `cargo run -p vyron-extensions --example online-catalog -- site/public/catalog`, con la clave de las actualizaciones en `VYRON_UPDATE_KEY` para firmar el índice.

## En Rythme

[Rythme](https://maxlestage.github.io/Rythme/) es un lenguaje pequeño, del autor de VYRON. La extensión es una carpeta con dos archivos, sin nada que construir: VYRON ejecuta el programa tal como está escrito. `extensions/lists` está escrita así. Su `extension.toml` dice `api = "1.1"` y `main = "main.ry"`:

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

VYRON llama a `run(cx)`. `cx` tiene los textos `command`, `language`, `locale`, `selection`, `text` y `path`, vacíos sin el permiso, y `cx.file("notes.txt")`, un archivo del proyecto (`Ok(texto)` o `Err(razón)`). `run` da un texto, que se pone en lugar de la selección; o un registro con `replace`, `notify`, [`panel`](extension-panels.md), [`problems`](extension-checks.md) o varios; o `()` para nada. En los dos, `Ok(texto)` y `Some(texto)` valen su texto, `None` nada, y `Err("razón")` no cambia nada y muestra por qué.

- Un error se dice con su línea, como `main.ry:4:3`: al instalar cuando el programa no se puede leer o un nombre no existe, si no cuando se ejecuta el comando. Lo que muestra el programa, y el código alrededor de un error, están en su tarjeta y en el panel *Salida*. Los errores del lenguaje están en inglés.
- Con Rythme instalado, `rythme check main.ry` encuentra los errores antes que VYRON, y `rythme test main.ry` ejecuta sus pruebas; ahí, `cx` es un registro que escribes tú, con `file: fn(path) = Ok("texto")` cuando `run` lee un archivo.
- Una función puede llamarse a sí misma hasta 600 niveles como mucho, y `rythme test` permite más: para un nivel por línea de un texto largo, usa `map`, `fold` o un bucle.
- Tiene los límites y los permisos de cualquier otra: sin red, sin reloj (`time()` vale 0, `sleep` se rechaza), sin archivos salvo por `cx.file`, un solo archivo de código. El primer comando de una sesión espera unos dos segundos, mientras VYRON prepara el lenguaje, y VYRON ocupa después unos 50 MB más; una sesión que no ejecuta ninguna no paga nada.

## Guardar datos

Un comando lo olvida todo cuando ha respondido. Con el permiso `storage` y `api = "1.2"`, una extensión guarda textos, cada uno con un nombre, de un comando y de un día para otro: para todos tus proyectos, o para el que está abierto.

- **En Rythme**: `cx.keep("nombre" texto)` guarda (`Ok(())`, o `Err(razón)`), y `()` en lugar del texto olvida; `cx.kept("nombre")` da `Some(texto)` o `None`; `cx.names()` da los nombres. Para el proyecto abierto: `cx.keep_here`, `cx.kept_here` y `cx.names_here`.
- **En Rust**: `keep`, `kept`, `forget` y `kept_names`, con `Place::Everywhere` o `Place::Project`, y la versión dicha al final: `vyron_extension::extension_for!("1.2", run);`.
- **Aparte**: ninguna otra extensión lee estos textos, y un proyecto no ve los de otro. Un comando que falla no cambia ninguno. Hay sitio para 1 MiB y 1000 textos en total, y lo mismo por proyecto; un nombre tiene 200 bytes como máximo. No están cifrados: no pongas ninguna clave.
- **Tuyos**: su tarjeta dice cuánto guarda y permite borrarlo. Una actualización lo encuentra; desinstalarla lo borra, tras una pregunta.

## Ejecutarse sola

Un comando puede ejecutarse cuando la persona abre un archivo o lo guarda, además de desde la paleta. Lo dice con `on`, un permiso lo concede, y el manifiesto dice `api = "1.3"`; el programa no cambia:

```toml
[[commands]]
id = "tidy"
title = "Tidy the end of the lines"
on = ["save"]
languages = ["python", "markdown"]
```

- **Cuándo**: `on` dice `"open"` (permiso `on.open`), `"save"` (`on.save`) o los dos. `languages`, opcional, se limita a los archivos de esos lenguajes, escritos como en `cx.language`.
- **Sobre qué**: la selección dada es todo el documento, y lo que se responde lo reemplaza; solo se toca lo que cambia, y el cursor se queda en su sitio. Al guardar, el resultado se guarda enseguida, sin ejecutar otra vez ninguna extensión.
- **Nunca** por el guardado automático, un agente o las pestañas de la última vez, ni en un archivo privado (`.env`, claves), ni en una carpeta que no es de confianza. Una respuesta que llega después de escribir algo se descarta.
- **Apartada**: la primera vez que se pasa de tiempo o de memoria, o tras tres fallos seguidos, ya no se ejecuta sola en esta ventana. La parte de abajo de la ventana lo dice, y su tarjeta permite recuperarla.

## La interfaz, API 1.9

Lo que el SDK escribe por ti, para quien escribe un módulo en otro lenguaje ([el panel](extension-panels.md#en-rust-y-en-otro-lenguaje), desde la 1.4, [las comprobaciones](extension-checks.md#en-rust-y-en-otro-lenguaje), desde la 1.5, y [el servicio](extension-services.md#en-rust-y-en-otro-lenguaje), desde la 1.6, tienen su página):

- el módulo exporta `memory`, `vyron_alloc(len) -> ptr` (el sitio de lo que VYRON envía), `vyron_run(ptr, len) -> i64` y `vyron_api() -> i32`, la versión para la que se hizo (mayor en los 16 bits altos, menor en los 16 bits bajos);
- `vyron_run` recibe el comando en JSON (`command`, `language`, `locale`, y con `editor.read`: `selection`, `text`, `path`) y responde en JSON (`replace_selection`, `notify`): su dirección en los 32 bits altos, su longitud en los 32 bits bajos, 0 para nada;
- solo puede importar de `vyron` `log(ptr, len)` y `read_file(ptr, len) -> i64`, que responde como `vyron_run`, o −1 sin el permiso, −2 si el archivo no existe, −3 si es demasiado grande; y desde la 1.2 `kept_get(place, ptr, len) -> i64`, `kept_set(place, ptr, len, texto, len) -> i64`, `kept_forget(place, ptr, len) -> i64` y `kept_names(place) -> i64` (un nombre por línea), `place` siendo 0 en todas partes y 1 para el proyecto: −1 sin el permiso, −2 si no hay nada, −4 sin proyecto, −5 sin sitio, −6 si el nombre no vale;
- cada comando, en Rythme también, tiene una instancia nueva y como mucho una décima de segundo de trabajo, más o menos, 3 s en total, 64 MiB de memoria, 8 MiB respondidos o leídos, 200 líneas de registro.

## Compatibilidad

La API 1.1 añadió Rythme, la 1.2 lo que se guarda, la 1.3 los que se ejecutan solos, la 1.4 los paneles, la 1.5 [los problemas encontrados](extension-checks.md), la 1.6 [el servicio](extension-services.md), la 1.7 [lo que pide](extensions.md#escribir-una), la 1.8 [Go](extension-in-go.md), la 1.9 los lugares exactos y [los temas](extension-themes.md). El SDK escribe para 1.0 con `extension!`. El manifiesto (`api = "1.0"`, 1.0 si falta) y el módulo (`vyron_api`) dicen la misma versión; VYRON la comprueba en cada arranque. La versión mayor debe ser la de VYRON, y la menor no posterior:

- una versión menor solo añade: un campo opcional, una nueva importación. Una extensión hecha para 1.0 funciona en todo VYRON de API 1.x: una de cada versión se guarda en las pruebas de VYRON, y sigue funcionando;
- una versión mayor puede cambiar o quitar cualquier cosa: una extensión hecha para otra versión mayor se rechaza, y el mensaje dice qué actualizar, VYRON o la extensión, que se reconstruye con el SDK de esa versión.

`vyron = ">=0.1"`, opcional, limita además las versiones de VYRON con las que funciona.
