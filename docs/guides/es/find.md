# Orientarte

[English](../en/find.md) · [Français](../fr/find.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Archivos y líneas

- `Ctrl+P`: un archivo con unas letras de su nombre.
- `Ctrl+G`: una línea (`120`, o `120:8` para la columna).
- `Ctrl+Mayús+Alt+O`: una carpeta o un archivo reciente.
- Un clic en la ruta encima del editor lista la carpeta; un clic en un archivo lo abre.

## Los símbolos

- `Ctrl+R`: una función o un tipo del archivo.
- `Ctrl+T`: un símbolo de todo el proyecto (con un servidor de lenguaje).
- *Ver › Mostrar el esquema*: los símbolos del archivo en árbol, el del cursor resaltado.

## Buscar

- `Ctrl+F` busca en el archivo, `Ctrl+Alt+F` reemplaza. Opciones: mayúsculas, palabra completa, expresión regular (`fn (\w+)` → `pub fn $1`). *Reemplazar todo* se deshace de una vez.
- `Ctrl+Mayús+F` busca en todo el proyecto; `…` muestra los archivos que incluir o excluir (`src/**/*.rs`).
- `Ctrl+Mayús+H` reemplaza en el proyecto; cada cambio se muestra antes de hacerse.
- `↑` en un campo de búsqueda trae las últimas búsquedas.

## Saltar y volver

| Tecla | Adónde |
| --- | --- |
| `F12`, `Ctrl+clic` | la definición |
| `Alt+F12` | la definición, en una tarjeta bajo la línea |
| `Mayús+F12` | todos los usos |
| `Alt+←`, `Alt+→` | atrás y adelante |
| `Ctrl+Mayús+Retroceso` | el último lugar que cambiaste |
| `F8` | el problema siguiente |
| `Ctrl+F2`, `Mayús+F2` | poner un marcador, ir al siguiente |

Las definiciones, los usos y los símbolos vienen de los [servidores de lenguaje](languages.md).
