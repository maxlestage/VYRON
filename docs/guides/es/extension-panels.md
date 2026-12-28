# Mostrar un panel desde una extensión

[English](../en/extension-panels.md) · [Français](../fr/extension-panels.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Para empezar: [Escribir una extensión](write-an-extension.md).

Una extensión puede mostrar un panel a la derecha del código: una lista, un formulario, lo que ha encontrado. Dice lo que contiene, y VYRON lo dibuja: sigue tu tema, tu tamaño de texto y tu teclado, y siempre lleva encima el nombre de la extensión. Una extensión no elige ni un color ni un icono, y no abre ninguna ventana: su panel no puede hacerse pasar por una pregunta de VYRON.

## Un ejemplo

Una lista de cosas por hacer, guardada para cada proyecto. Su `extension.toml` dice `api = "1.4"`, pide el permiso `panel`, y nombra en `panel` el comando que lo describe. Con `palette = false`, un comando solo se ejecuta desde el panel:

```toml
id = "nora.todo"
name = "To do"
version = "1.0.0"
author = "Nora Petit"
api = "1.4"
main = "main.ry"
permissions = ["panel", "storage"]
panel = "show"

[[commands]]
id = "show"
title = "Show what is to be done"

[[commands]]
id = "add"
title = "Add"
palette = false

[[commands]]
id = "done"
title = "Done"
palette = false
```

Y su `main.ry`, en Rythme:

```rythme
fn run(cx)
  before = lines(unwrap_or(cx.kept_here("list") ""))
  what = trim(cx.field("what"))
  now = match cx.command
    "add" if what != "" -> push(before what)
    "done" -> filter(before fn(one) = one != cx.pressed)
    _ -> before
  end
  if now != before then cx.keep_here("list" join(now "\n"))? else ()
  rows = map(now fn(one) = {row: one detail: "Click it once done" runs: "done" with: one})
  form = [
    {field: "what" label: "What is to be done" value: "" runs: "add"}
    {button: "Add" runs: "add"}
  ]
  {panel: {title: "{len(now)} to do" items: form + rows}}
end
```

*Instalar desde una carpeta*, y luego ejecuta *Show what is to be done* desde la paleta, o *Ver su panel* en su tarjeta.

## Lo que contiene

`run` da `{panel: {title: … items: […]}}`, con `replace` y `notify` también si quiere. `items` va de arriba abajo; cada uno es un texto, o un registro nombrado por su primer campo:

- `"un texto"` o `{text: … tone: …}`: `tone` es `"quiet"` (discreto), `"good"` (bueno) o `"warning"` (atención);
- `{heading: …}`, un título, y `{line: true}`, una raya;
- `{button: "Add" runs: "add" with: "…"}`: un clic ejecuta este comando de la extensión, y `cx.pressed` es lo que dice `with`;
- `{row: "Leche" detail: "2 litros" runs: … with: …}`: una fila de una lista, que un clic puede ejecutar; o `{row: … opens: "src/till.py" line: 12}`, que abre ese archivo del proyecto;
- `{field: "what" label: … value: … runs: …}`: un campo donde escribir; Intro ejecuta `runs`;
- `{check: "all" label: … on: true}`, una casilla, y `{choice: "shop" label: … of: ["Aquí" "Allí"] value: …}`, una elección.

`cx.field("what")` es lo que contiene un campo, `"true"` o `"false"` para una casilla, vacío cuando el comando no se ejecuta desde el panel. Lo que la persona ha escrito se queda, salvo si un comando ejecutado desde el panel da un `value`: `""` vacía el campo.

## Cuándo cambia

- **A la vista**: cuando la persona ejecuta un comando que da un panel. Uno que [se ejecuta solo](write-an-extension.md#ejecutarse-sola) solo vuelve a describir el panel que ya está.
- **Un comando a la vez**: sus botones esperan mientras trabaja. Un comando que falla no cambia nada del panel, y dice por qué.
- **Otro idioma**: el comando nombrado por `panel` se ejecuta otra vez; `cx.locale` dice cuál.
- **Otro proyecto**: los paneles se cierran. Desinstalar la extensión, o desactivarla, cierra el suyo.

## En Rust, y en otro lenguaje

`panel::Panel` del SDK lo describe, `panel::field` y `panel::pressed` lo leen, con `extension_for!("1.4", run)`:

```rust
let what = field("what").unwrap_or_default();
Panel::titled("To do")
    .field("what", "What is to be done", Some(""), Some("add"))
    .button("Add", "add", "")
    .row(Row::new(&what).runs("done", &what))
    .show()
```

Un módulo escrito sin el SDK importa de `vyron` `panel_show(ptr, len) -> i64`, que recibe el panel en JSON, con los mismos nombres de antes; `panel_field(ptr, len) -> i64` y `panel_pressed() -> i64`, que responden como `read_file`: −1 sin el permiso, −2 si no hay nada, −3 si el panel es demasiado grande. Hay sitio para 1.000 elementos y 512 KiB; un texto de más de 2.000 caracteres se corta.
