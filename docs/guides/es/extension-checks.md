# Una extensión como paso de un flujo

[English](../en/extension-checks.md) · [Français](../fr/extension-checks.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Para empezar: [Escribir una extensión](write-an-extension.md) y [los flujos](run-and-debug.md).

Una comprobación que escribiste como extensión puede ser un paso de `vyron.workflow.toml`. Mira los archivos que nombra el paso y dice qué está mal; entonces el paso falla, muestra cada lugar y lo siguiente espera.

## Un ejemplo

Encuentra los `TODO` que no dicen de quién son. Su `extension.toml`:

```toml
id = "nora.todos"
name = "Todos"
version = "1.0.0"
author = "Nora Petit"
api = "1.5"
main = "main.ry"
permissions = ["editor.read"]

[[commands]]
id = "check"
title = "Find the TODOs that name nobody"
```

Y su `main.ry`:

```rythme
fn is_lonely(line) = contains(line "TODO") and not contains(line "TODO(")

fn run(cx)
  numbered = enumerate(lines(cx.text))
  lonely = filter(numbered fn(one) = is_lonely(one[1]))
  {problems: map(lonely fn(one) = {line: one[0] + 1 text: "This TODO names nobody"})}
end
```

*Instalar desde una carpeta* y luego añade el paso: a mano como aquí, o desde la ventana de los flujos con *Cambiar* y *Un comando de extensión*.

```toml
format = 1

[[workflow]]
id = "ready"
name = "Listo para enviar"

[[workflow.step]]
id = "todos"
name = "Cada TODO tiene un nombre"
extension = "nora.todos/check"
files = ["src", "!src/old"]

[[workflow.step]]
id = "tests"
run = "python -m unittest"
```

`extension` dice la extensión, `/` y luego el comando.

## Lo que recibe

- **Con `files`**: el comando se ejecuta una vez por archivo, uno tras otro. Lo recibe como si estuviera abierto y seleccionado entero (`cx.text`, `cx.selection`, `cx.path`, `cx.language`), lo que pide `editor.read`. 5.000 archivos como máximo.
- **Sin `files`**: se ejecuta una sola vez, sin documento. Con `project.read`, lee ella misma lo que necesita con `cx.file`.
- **Dejados aparte**, y dichos en lo que escribió el paso: los archivos privados (`.env`, claves), lo que no es texto y los archivos de más de 4 MiB. Si no se le puede dar ninguno, el paso falla: nunca pasa sin haber mirado.

## Lo que responde

`problems` es una lista de `{line: … text: …}`, con `file: "src/till.py"` para otro archivo que el recibido. Nada que decir: el paso pasa. Hay sitio para 200 por comando.

- `Err("razón")` también es un problema, el del archivo recibido.
- Un `replace` distinto del texto se vuelve «cambiaría este archivo»: un comando que da formato sirve así de comprobación. **Nunca se escribe nada** en el proyecto.
- `notify` y lo que imprime están en la salida del paso. Un panel se ignora.

Lanzado desde la paleta, o solo con `on = ["save"]`, el mismo comando subraya esos lugares en el texto y los añade a la pestaña *Problemas*, con su nombre. Lanzado otra vez, sustituye lo que había dicho del documento; al cerrarlo, desaparece.

## El lugar exacto, y la gravedad

Con `api = "1.9"`, un problema también puede decir sus caracteres y si es grave:

```rythme
{line: 12 from: 5 to: 9 kind: "error" text: "This TODO names nobody"}
```

- `from` es el primer carácter, contado desde 1, `to` el que sigue al último. Sin ellos, se subraya toda la línea.
- `kind` vale `"error"`, `"warning"` (sin decir nada) o `"info"`. Un paso falla con los dos primeros; una información solo se escribe en su salida.

## Todos los archivos del proyecto

`cx.files()` da las rutas de los archivos del proyecto, en un `Result`, como las toma `cx.file`. Pide `project.read` y `api = "1.9"`. 20.000 como máximo, sin los que tus ajustes excluyen ni los que guardan secretos.

## Como los demás pasos

- Se dibuja, espera, se detiene y se reanuda. *Detener* lo corta entre dos archivos.
- Con `files`, no se rehace cuando ni esos archivos ni la extensión cambiaron. Una extensión que lee el proyecto (`project.read`) o guarda datos (`storage`) siempre se ejecuta de nuevo: lo que responde puede depender de otra cosa.
- **Ningún derecho más**: los que aceptaste al instalarla, una décima de segundo de trabajo y 3 s por archivo. El archivo del proyecto no instala nada: si la extensión falta o está desactivada, el paso lo dice y se detiene. Instálala y luego *Reanudar*.
- `keys`, `makes`, `keep`, `writes`, `limit` y `tries` solo van con un comando.

## En Rust, y en otro lenguaje

`problem(línea, texto)` y `problem_in(ruta, línea, texto)` del SDK, con `extension_for!("1.5", run)`:

```rust
for (at, line) in cx.text.unwrap_or_default().lines().enumerate() {
    if line.contains("TODO") && !line.contains("TODO(") {
        problem(at as u32 + 1, "This TODO names nobody");
    }
}
```

Un módulo escrito sin el SDK importa de `vyron` `problem(ptr, len, line, ptr, len)`: la ruta, vacía para el archivo recibido, la línea desde 1 y el texto, de 1.000 bytes como máximo.

Para el lugar exacto, con `extension_for!("1.9", run)`: `problem_at(&Found { line, from, to, kind: Kind::Error, what, path: "" })`, y `files()`. En Go, `vyron.ProblemAt(vyron.Found{…})` y `vyron.Files()`. Sin SDK, `problem_at(ptr, len, line, from, to, kind, ptr, len)`, donde `kind` vale 1 para un error, 2 para un aviso, 3 para una información, y `list_files() -> i64`, una ruta por línea.
