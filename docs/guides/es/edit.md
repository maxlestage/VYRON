# Editar el código

[English](../en/edit.md) · [Français](../fr/edit.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Varios cursores

- `Ctrl+D` selecciona la palabra y luego añade un cursor en su siguiente aparición; `Ctrl+Mayús+L` las toma todas.
- `Alt+clic` añade un cursor; `Ctrl+Alt+↑` y `Ctrl+Alt+↓` añaden uno encima o debajo.
- `Alt+Mayús+arrastrar` selecciona una columna; `Mayús+Alt+I` pone un cursor al final de cada línea seleccionada.
- `Esc` vuelve a un solo cursor; `Ctrl+U` deshace el último movimiento de cursor.

Lo que escribes ocurre en cada cursor, y un solo deshacer lo devuelve. El menú *Selección* lo reúne todo.

## Las líneas

| Tecla | Qué hace |
| --- | --- |
| `Ctrl+/` | comentar o descomentar, en el lenguaje del archivo |
| `Alt+↑`, `Alt+↓` | mover la línea |
| `Alt+Mayús+↑`, `Alt+Mayús+↓` | copiar la línea arriba o abajo |
| `Ctrl+Mayús+D`, `Ctrl+Mayús+K` | duplicar, borrar la línea |
| `Ctrl+Intro`, `Ctrl+Mayús+Intro` | abrir una línea debajo, encima |
| `Alt+Mayús+→` | ampliar la selección: palabra, cadena, paréntesis, bloque |

## Transformar el texto

El menú *Edición › Transformar* (y la paleta) actúa sobre la selección, o sobre todo el archivo o la palabra del cursor: ordenar líneas, quitar duplicados, unir o separar líneas, cambiar mayúsculas (`snake_case`, `camelCase`…), alinear en `=`, ordenar o alinear columnas CSV, codificar o descodificar, escapar una cadena, calcular `12*3+4`, insertar un UUID o una fecha, alternar `true` y `false`.

## Escribir menos

- **Fragmentos**: un prefijo y `Tab` (`fn`, `test`, `for`…). Los tuyos van en `snippets/` junto a los ajustes, o en `.vyron/snippets/` para el equipo.
- **Emmet** en HTML y CSS: `ul>li.item$*3` y `Tab`.
- Las **etiquetas** se cierran solas en HTML, XML y JSX.
- `Ctrl+Mayús+Alt+R` graba una macro, `Ctrl+Mayús+Alt+P` la repite. *Edición › Guardar la macro como comando* la convierte en [uno de tus comandos](settings.md).
- `Ctrl+Mayús+Alt+V` pega desde el historial de las 30 últimas copias.

## Leer el código

- `Alt+Z` ajusta las líneas largas.
- `Ctrl+Mayús+[` y `Ctrl+Mayús+]` pliegan y despliegan un bloque; *Edición › Plegado* pliega por nivel.
- `Ctrl+\` divide el editor; `Ctrl+Alt+Z` deja solo el código (modo concentración).
- La franja del borde derecho muestra los cambios, las coincidencias y los errores de todo el archivo.

## Los archivos que no son texto

Las imágenes se abren en un visor, los archivos binarios en hexadecimal, los notebooks (`.ipynb`) en celdas. Un archivo en otra codificación que UTF-8 se lee y se guarda en la suya; un clic en la codificación o en `LF`/`CRLF` de la barra de estado la cambia.
