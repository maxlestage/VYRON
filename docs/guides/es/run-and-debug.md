# Ejecutar, probar y depurar

[English](../en/run-and-debug.md) · [Français](../fr/run-and-debug.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## El terminal

`` Ctrl+` `` abre tu shell en la carpeta del proyecto; `` Ctrl+Mayús+` `` abre otro. La flecha junto a `+` elige otro shell. `Ctrl+Mayús+5` divide el terminal, `Ctrl+F` busca en su salida, `Ctrl+clic` en `src/main.rs:12:5` abre el archivo en esa línea.

Un programa que quiere escribir en tu portapapeles pregunta antes.

## Las tareas

VYRON reconoce de qué está hecho un proyecto por sus archivos, y propone construirlo, probarlo y lanzarlo:

- Rust (`Cargo.toml`), JavaScript y TypeScript (`package.json`, con npm, pnpm, yarn o bun), Go, Python, Rythme y Facile;
- C y C++ con CMake (también sus *presets*, los que valen para este ordenador), Java y Kotlin con Maven o Gradle, .NET, PHP con Composer, Ruby, Swift, Dart y Flutter, Elixir, Zig;
- un `Makefile`, un `justfile` y, al final, los scripts de Shell en la raíz y en `scripts` cuya primera línea dice qué los ejecuta (`#!/bin/sh`).

**Los proyectos de dentro también cuentan**: un `package.json` en `site/` o un `go.mod` en `services/api/` dan sus tareas, lanzadas en su carpeta, que está escrita junto al nombre. Si la carpeta abierta no tiene nada que construir, VYRON toma el proyecto del archivo abierto, o el único que encuentra, o te muestra la lista. Mira cuatro niveles de carpetas y veinticuatro proyectos como máximo, y deja de lado una carpeta que es otro repositorio Git.

- `Ctrl+Mayús+B` compila; *Ejecutar las pruebas* lanza los tests; *Ejecutar una tarea…* lo lista todo; *Repetir la última tarea* repite la última.
- La pestaña de una tarea dice cómo terminó: *Correcto*, *Fallo* o *Detenido*, con su duración. `Intro` abre allí un shell; *Work Journal* también lo guarda. Con Nushell, WSL u otro shell que no sea bash, zsh, fish, sh, ksh, PowerShell o cmd, VYRON no puede saberlo y no muestra nada.
- Tus propias tareas van en `.vyron/tasks.toml`:

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run u other
```

**La versión correcta de las herramientas.** Antes de una tarea, unos tests, una compilación, un flujo o una depuración en Rust, Node.js, Python o Go, VYRON lee la versión que pide el proyecto (`rust-toolchain.toml`, `.nvmrc`, `pyproject.toml`, `go.mod`…) y la compara con la que se lanzaría. Si no está, lo dice antes del fallo, con el comando que la instala cuando lo conoce. Nada se instala sin tu acuerdo; *Ejecutar de todos modos* vale hasta que cierres. *Herramientas y versiones del proyecto* (paleta) lo muestra todo a la vez.

**Debug o Release** se elige una vez por proyecto, en esa misma ventana o con *Cambiar de perfil: Debug o Release*. La elección vale para las tareas de Cargo, CMake, .NET, Swift y Zig; la barra de estado escribe *Release* mientras dure. Los flujos y el depurador no cambian.

**Build Center.** *Herramientas › Build Center* construye y muestra cada error: un clic abre su línea. Una construcción iniciada con `Ctrl+Mayús+B` también llega ahí. Al lado, cuánto tardó y qué cambió desde la anterior: errores nuevos, errores que ya no aparecen. Las sesenta últimas se guardan por proyecto, en tu ordenador, con los secretos ocultos, hasta *Olvidar el historial*. Lee la mayoría de los lenguajes de la lista de arriba; si la construcción falla sin un error reconocido, muestra las últimas líneas de la herramienta.

## Comprobarlo todo en un gesto

*Herramientas › Flujos* lanza varios pasos uno tras otro (formato, análisis, secretos, tests, construcción) y se detiene en el primero que falla. Allí están dibujados, unidos a lo que esperan; un clic en uno muestra lo que escribe, y *Cambiar* lo ajusta o lo enlaza sin tocar el resto del archivo. El proyecto los escribe en `vyron.workflow.toml`, en su raíz; si no tiene ninguno, la ventana te propone uno, hecho de lo que el proyecto ya sabe hacer. *Añadir un flujo* crea otros.

```toml
format = 1

[[workflow]]
id = "verify"
name = "Comprobar todo"

[[workflow.step]]
id = "secrets"
check = "secrets"

[[workflow.step]]
id = "tests"
task = "cargo: test"

[[workflow.step]]
id = "build"
run = "cargo build --release"
```

- Un paso lleva `run` (un comando), `task` (una tarea del proyecto), `check` (una comprobación de VYRON: `secrets` o `security`) o [`extension`](extension-checks.md) (una comprobación de una extensión). Con `needs = ["tests"]`, espera al paso nombrado y no al de arriba.
- Los pasos que no esperan a los mismos avanzan a la vez. `limit = "10m"` detiene un comando demasiado largo, `tries = 3` le da tres intentos, `when = "failed"` o `"always"` lo lanza después de un fallo, `on = ["linux"]` lo reserva a un sistema.
- Un paso con `ask = "¿Publicar?"` espera tu acuerdo, y solo lo da tu clic. Con `keys = ["SHOP_TOKEN"]`, su comando recibe una clave que pegas una vez: se queda en el llavero de tu sistema, para este proyecto, y se oculta en todo lo que escriben los pasos. Si el comando cambia, VYRON te lo enseña antes de darle la clave.
- Con `start = ["save", "commit"]` en el flujo, aparece la casilla *Empezar solo*. Si la marcas, empieza cuando guardas o cuando haces un commit en VYRON; nunca por lo que escribe un agente o el propio flujo, ni en una carpeta sin confianza. Si sus pasos cambian, VYRON espera a que vuelvas a marcarla.
- Un paso que dice lo que lee, `files = ["src", "*.toml"]`, no se rehace mientras esos archivos sean los mismos: aparece «sin cambios». `makes = ["dist"]` nombra lo que fabrica; si falta, el paso vuelve a lanzarse. `keep = ["dist"]` guarda cada versión, para compararla, comprobarla o recuperarla en *Archivos guardados*, con su commit, sus comandos y sus herramientas; *Rehacer para comparar* dice si sale la misma. Ante la duda, se rehace, y la ventana dice por qué. *Rehacer todo* lo lanza todo.
- Un paso que dice dónde escribe, `writes = ["target"]`, trabaja protegido: lee el proyecto salvo sus archivos privados, ninguno de tus otros archivos, y solo escribe ahí. Solo tiene Internet con `internet = true`: descarga en un paso, construye en el siguiente. En Windows, y con un Linux anterior a 6.2, ese muro no existe: el paso no se lanza, y lo dice.
- Un paso de la lista muestra lo que ha escrito; un secreto encontrado lleva a su línea. Con `target = "production"`, el flujo [despliega](deploy.md): VYRON muestra primero lo que sale, y recuerda lo que está puesto. Tras tres ejecuciones, la ventana dice cuánto suele durar, luego el tiempo que queda, y da consejos: dos pasos para hacer juntos, uno que falla la mitad de las veces. Un consejo abre los ajustes del paso; solo *Guardar* escribe.
- Un archivo con errores, o cuyos pasos se esperan en círculo, no lanza nada: cada error se muestra con su línea, y un clic lleva allí.
- Si VYRON se cierra a la mitad, o lo detienes tú: *Reanudar* sigue desde el paso cortado, sin repetir lo que ya había terminado. Si un archivo del proyecto ha cambiado desde entonces, VYRON lo dice. *Historial* muestra los cincuenta últimos, con lo que escribieron sus pasos; los secretos reconocidos se ocultan.
- Si el archivo ha cambiado desde que lo viste, VYRON muestra el nuevo y espera a que lo lances otra vez.

## Depurar

1. Haz clic en el margen (o `F9`) para poner un punto de interrupción. Un clic derecho dice cuándo se detiene: si una condición es verdadera, a partir de una pasada, o para escribir un mensaje sin parar (`total = {total}`).
2. `F5` compila e inicia el programa bajo el depurador (lldb-dap o GDB para Rust, C y C++, debugpy para Python, Delve para Go, el del propio Rythme para Rythme, Node.js para JavaScript y TypeScript). No espera los símbolos que el sistema querría descargar de Internet con LLDB; para tenerlos, nombra su servidor en tu `~/.lldbinit`.
3. Cuando se detiene, el panel *Depuración* muestra las variables, la pila de llamadas y una consola; los valores también se escriben al final de las líneas.
4. `F10`, `F11`, `Mayús+F11` pasan por encima, entran, salen; `F6` pausa, `Mayús+F5` detiene.
5. ¿Ya hay un programa en marcha? *Depuración › Conectarse a un programa en marcha* muestra los del ordenador, primero los del proyecto. Se detiene entonces en tus puntos de interrupción sin iniciarse de nuevo, y sigue cuando detienes la depuración o cierras VYRON. Lo que escribe se queda en su terminal. Rust, C, C++, Go, Python y Node.js; Python necesita GDB en Linux. Si Linux lo impide, VYRON da el comando que lo permite.

### Cuando el programa falla

Se detiene solo donde ocurrió el error, sin punto de interrupción: una excepción que nada captura en Python, C++, JavaScript o TypeScript, un acceso a memoria prohibida o una división entre cero en C, un `panic!` en Rust, un `panic` en Go, un error en Rythme. El motivo se escribe al final de la línea y arriba en el panel, y puedes mirar las variables.

En Python, C++, JavaScript y TypeScript, marca *Detenerse también en los errores que el programa captura* para ver cada error en cuanto se lanza. Actúa enseguida, incluso mientras el programa se ejecuta; con GDB, VYRON lo pausa un instante para ello y luego lo reanuda.

### Dar argumentos al programa

Escríbelos en el campo *Argumentos de…* del panel *Depuración*, antes de `F5`. VYRON los recuerda para cada programa de cada proyecto, en sus propios archivos y no en tu proyecto: no pongas ahí una contraseña.

- Un argumento con espacios va entre comillas: `--nombre "Nora Petit"` o `--nombre 'Nora Petit'`.
- Una `\` sigue siendo una `\`, como en `C:\tienda\precios.csv`. Escribe `\"` para dar una comilla al programa. Entre comillas, duplica la `\` del final: `"C:\mis precios\\"`.
- Todo lo demás llega tal cual: `*`, `$HOME` y `~` no se sustituyen. Es igual en Linux, macOS y Windows.

### Rust

`F5` ejecuta el programa del paquete, o bien el ejemplo o el programa de `src/bin` que está abierto. En un archivo de `tests/`, y en un archivo con tests de una biblioteca sin programa, ejecuta los tests del archivo, uno tras otro. En un paquete que tiene un programa, se ejecuta el programa, incluso desde un archivo con tests.

### Python

VYRON ejecuta tu programa con el entorno del proyecto (`.venv`, `venv` o `env`, junto al archivo o más arriba en el proyecto), y si no con el Python del ordenador. El depurador, `debugpy`, puede estar instalado en uno u otro; si falta, VYRON da el comando que hay que escribir. Si el entorno ya no arranca, por ejemplo tras una actualización de Python, te lo dice y da el comando que lo rehace.

En un archivo de tests (`test_*.py`), `F5` ejecuta sus tests: con pytest si el proyecto lo usa, y si no con `unittest`, que viene con Python.

Los otros programas de Python que inicia el tuyo se ejecutan normalmente, sin detenerse en los puntos de interrupción.

### Go

`F5` compila e inicia el paquete del archivo abierto, si es un programa (`package main`); en un archivo `_test.go`, ejecuta los tests del paquete. En una biblioteca, te pide que abras uno u otro. Hacen falta Go y su depurador, Delve: si falta uno, o si es demasiado antiguo, VYRON te dice cómo instalarlo.

### JavaScript y TypeScript

`F5` ejecuta el archivo abierto con el Node.js del ordenador, sin nada más que instalar. TypeScript necesita Node.js 22.18 o posterior, o la herramienta `tsx` en tu proyecto; un archivo `.jsx` o `.tsx` necesita `tsx`, y VYRON da el comando que la añade. En un archivo de tests, ejecuta sus tests con Jest, Vitest, Mocha o Node.js, según el proyecto. Las páginas abiertas en un navegador no se depuran, ni los otros programas que inicia el tuyo.

### Rythme

`F5` ejecuta el archivo abierto con el depurador de Rythme. Ejecuta programas, no tests: en un archivo que solo tiene tests, VYRON da el comando que los ejecuta.

## Los tests

*Entender › Test Radar* ejecuta los tests, uno solo o solo los que fallaron, muestra las líneas que nunca prueban y guarda su historia: [la página de los tests](tests.md).

## Probar, previsualizar, medir

- *Herramientas › Code Playground* (`Ctrl+Alt+X`) ejecuta un trozo de código en unos quince lenguajes, sin proyecto.
- *Ver › Vista previa web en vivo* sirve una página HTML que sigue lo que escribes. Los archivos ocultos (`.env`, `.git`) nunca se sirven.
- Un notebook (`.ipynb`) ejecuta sus celdas con el Python del proyecto: `Mayús+Intro`.
- *Herramientas › Performance Observatory* (`Ctrl+Alt+E`) mide un comando; *Herramientas › Build Flow* (`Ctrl+Alt+U`) dibuja una compilación de Rust. Si algo más se ejecutaba en el proyecto mientras tanto, lo dicen: esas cifras no se comparan con otras. Puedes cerrar su ventana, o pasar a otro proyecto durante treinta minutos como mucho: la barra de estado dice cuándo termina.
- En la misma ventana, la pestaña *Por función* dice qué función de tu proyecto toma el tiempo de cálculo, o retiene la memoria, y lleva a la línea. VYRON ejecuta el comando una vez, grabado por `samply` (el tiempo) o `heaptrack` (la memoria, en Linux), que instalas tú; la ventana da el comando. Con `cargo run` o `cargo test`, compila antes aparte, sin tocar tus compilaciones; en C o C++, compila con `-g`. Si Linux rechaza la grabación, solo un administrador puede autorizarla. Deja que el programa termine: detenerlo abandona la grabación.
- **Saber si has ralentizado un comando**: *Medir 8 veces*, junto a *Observar*, lo ejecuta ocho veces seguidas. Repítelo tras un cambio: VYRON dice «un 49 % más de tiempo», o de memoria, y desde qué commit. Por debajo del 10 %, o si el azar basta para explicarlo, no dice nada. *Es intencionado* hace que la comparación vuelva a empezar desde ahí. *A medida que cambia el código* muestra cada estado medido; todo se queda en tu ordenador, de una sesión a otra, y necesita un repositorio Git.
