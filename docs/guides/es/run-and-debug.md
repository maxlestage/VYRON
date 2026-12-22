# Ejecutar, probar y depurar

[English](../en/run-and-debug.md) · [Français](../fr/run-and-debug.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## El terminal

`` Ctrl+` `` abre tu shell en la carpeta del proyecto; `` Ctrl+Mayús+` `` abre otro. La flecha junto a `+` elige otro shell. `Ctrl+Mayús+5` divide el terminal, `Ctrl+F` busca en su salida, `Ctrl+clic` en `src/main.rs:12:5` abre el archivo en esa línea.

Un programa que quiere escribir en tu portapapeles pregunta antes.

## Las tareas

VYRON encuentra lo que el proyecto sabe hacer: `Cargo.toml`, los scripts de `package.json`, un `Makefile`, un `justfile`, `go.mod`, `rythme.toml`, una aplicación Facile (`app.ry`).

- `Ctrl+Mayús+B` compila; *Ejecutar las pruebas* lanza los tests; *Ejecutar una tarea…* lo lista todo; *Repetir la última tarea* repite la última.
- Tus propias tareas van en `.vyron/tasks.toml`:

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run u other
```

## Depurar

1. Haz clic en el margen (o `F9`) para poner un punto de interrupción.
2. `F5` compila e inicia el programa bajo el depurador (lldb-dap o GDB para Rust, C y C++, debugpy para Python, el del propio Rythme para Rythme).
3. Cuando se detiene, el panel *Depuración* muestra las variables, la pila de llamadas y una consola; los valores también se escriben al final de las líneas.
4. `F10`, `F11`, `Mayús+F11` pasan por encima, entran, salen; `F6` pausa, `Mayús+F5` detiene.

## Los tests

*Herramientas › Test Radar* (`Ctrl+Alt+Q`) ejecuta los tests y guarda su historia: el test que acaba de romperse, los inestables, los más lentos.

## Probar, previsualizar, medir

- *Herramientas › Code Playground* (`Ctrl+Alt+X`) ejecuta un trozo de código en unos quince lenguajes, sin proyecto.
- *Ver › Vista previa web en vivo* sirve una página HTML que sigue lo que escribes. Los archivos ocultos (`.env`, `.git`) nunca se sirven.
- Un notebook (`.ipynb`) ejecuta sus celdas con el Python del proyecto: `Mayús+Intro`.
- *Herramientas › Performance Observatory* (`Ctrl+Alt+E`) mide un comando; *Herramientas › Build Flow* (`Ctrl+Alt+U`) dibuja una compilación de Rust.
