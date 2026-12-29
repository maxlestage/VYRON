# Una extensión que trae temas

[English](../en/extension-themes.md) · [Français](../fr/extension-themes.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Una extensión puede traer temas de colores. La que no trae nada más no tiene programa: basta un solo archivo, y nada se ejecuta.

## Un ejemplo

Una carpeta, con solo este `extension.toml`:

```toml
id = "nora.nine-themes"
name = "Two evenings"
version = "1.0.0"
author = "Nora Petit"
api = "1.9"

[[themes]]
name = "Evening"
kind = "dark"
extends = "VYRON Dark"

[themes.colors]
background = "#101418"
accent = "#ffb454"

[themes.syntax]
keyword = "#ffb454"

[[themes]]
name = "Late evening"
extends = "Evening"
colors = { background = "#000000" }
```

*Instalar desde una carpeta*, en la vista Extensiones, y luego *Ajustes*, *Tema*: los dos están en la lista, con los demás.

## Lo que escribe un tema

- `name`: su nombre en la lista, de 1 a 60 caracteres.
- `extends`: el tema del que toma todo lo que no dice. Puede ser de VYRON, u otro de la extensión, escrito antes.
- `kind`: `"dark"` o `"light"`; sin él, el del tema que extiende.
- `colors` y `syntax`: los colores de la interfaz y del código, escritos `#rrggbb`. Son los mismos nombres que en [los temas de VYRON](../../../themes/vyron-dark.toml).

Un nombre de color desconocido o un color mal escrito impide la instalación, y dice cuál. 20 temas como máximo por extensión.

## Con comandos también

Los `[[themes]]` se escriben en cualquier extensión, junto a sus comandos, con `api = "1.9"`. No piden ningún permiso.

## Lo que ve la persona

- Antes de la instalación, VYRON muestra los nombres de los temas. No cambia el que está elegido.
- Ningún tema sustituye a otro: si el nombre ya existe, se añade el de la extensión, como «Evening (Two evenings)».
- Cuando la extensión se desactiva o se quita, sus temas se van. Si uno de ellos estaba elegido, VYRON toma el suyo; la elección queda en los ajustes, y vuelve con la extensión.
- Se [firma](sign-an-extension.md), se publica y se actualiza como las demás.
