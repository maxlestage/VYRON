# VYRON — Code without limits.

[English](README.md) · [Français](README.fr.md) · **Español**

**VYRON**, el IDE profesional de nueva generación escrito exclusivamente en Rust (`crates/`), y su sitio de presentación (`site/`).
El sitio está escrito **únicamente en [Rythme](https://github.com/maxlestage/Rythme)**, con el framework web **[Facile](https://github.com/maxlestage/Facile)**.

**En línea:** https://maxlestage.github.io/VYRON/

## Qué contiene

- **16 páginas por idioma**: el inicio, 13 páginas (funciones, lenguajes, herramientas, IA, extensiones, exclusivas, arquitectura, rendimiento, seguridad, descarga, hoja de ruta, FAQ, acerca de), el aviso legal y la privacidad. Cada página tiene su color, una cabecera animada y enlaces a las páginas anterior y siguiente.
- **3 idiomas**: francés (`/`), inglés (`/en/`) y español (`/es/`), con `hreflang`, un sitemap y una página 404 traducida.
- **Mobile first**, sin desplazamiento horizontal en ningún ancho (comprobado de 320 px a escritorio).
- **Muchas animaciones**, solo en CSS: transiciones entre páginas (View Transitions), donde el icono de una tarjeta vuela hacia la cabecera de su página; aurora, estrellas, letras en 3D, escritura, contadores, apariciones al desplazarse, indicadores, órbitas y cinta animada. Todas se detienen con `prefers-reduced-motion`.
- **4 islas vivas escritas en Rythme**, compiladas a WebAssembly por Facile:
  - un editor que escribe Rust, RYTHME y Python, con sugerencias de IA y compilación;
  - una paleta de comandos;
  - un asistente de IA que propone un diff;
  - un selector de temas.
- **PWA**: un manifiesto, un service worker, un modo sin conexión e iconos instalables.
- **Un footer completo**: producto, funciones, desarrolladores, ecosistema, plataformas, páginas legales y selector de idioma.

## El software (7 fases de 10 terminadas)

VYRON en sí está en `crates/`, en Rust (edición 2024, Rust 1.100), con una interfaz dibujada por **egui**.

```
crates/
  vyron-core        comandos, atajos, lenguajes, registro, textos fr / en / es
  vyron-editor      el motor de texto propio de VYRON: una cuerda equilibrada, selecciones, historial
  vyron-settings    ajustes TOML (usuario, luego proyecto), temas, carpetas recientes
  vyron-filesystem  árbol del proyecto, UTF-8 / UTF-16, LF / CRLF, guardado atómico, hilo de archivos
  vyron-git         Git: estado del repositorio, líneas cambiadas, confirmar, ramas, sincronizar
  vyron-lsp         servidores de lenguaje (LSP): errores, autocompletado, definiciones, renombrado
  vyron-terminal    el terminal: el shell en un pseudoterminal, un emulador VT completo
  vyron-dap         el depurador (DAP): lldb-dap, GDB, debugpy, Delve
  vyron-ai          el asistente: proveedores, modelos locales, tokens y precios
  vyron-agent       el agente autónomo: herramientas limitadas al proyecto, cada cambio se puede deshacer
  vyron-extensions  las extensiones: entorno aislado Wasmtime, permisos, instalación, catálogo
  vyron-extension-sdk  el SDK oficial en Rust para escribir una extensión
  vyron-nvim        Neovim (opcional): nvim --embed, ventana a ventana (ext_multigrid), como Neovide
  vyron-ui          la ventana: menús, explorador, pestañas, editor, paneles, paleta, preferencias
  vyron-app         el programa `vyron`
themes/             35 temas: 31 de VYRON, Ayu (Dark, Mirage, Light) y Dracula
```

Lo que ya funciona: abrir una carpeta o archivos (también arrastrando), recorrer el proyecto y trabajar con sus archivos desde el explorador (clic derecho: nuevo archivo o carpeta, `a/b/c.rs` creando las carpetas por el camino, renombrar, mover a la papelera, copiar la ruta, mostrar en el gestor de archivos, un terminal en esa carpeta), reordenar las pestañas arrastrándolas, cerrar pestañas por montones (clic derecho en una pestaña: las demás, las de la derecha, las guardadas, todas; VYRON pregunta por cada archivo modificado, uno tras otro; `Ctrl+Mayús+T` reabre la última cerrada, con el cursor en su sitio), editar con deshacer y rehacer, guardar sin dejar nunca un archivo a medias (o dejar que VYRON guarde solo, un momento después del último cambio o al salir de la pestaña: *Archivo › Guardado automático*), seguir los archivos cambiados por otro programa (Git, un formateador…): releídos si no hay nada sin guardar, si no un aviso y *Recargar desde el disco*, conservar la codificación y los finales de línea de cada archivo, la paleta de comandos (`Ctrl+Mayús+P`), ir al archivo, buscar y reemplazar, buscar en todo el proyecto, las preferencias, 35 temas, tres idiomas, paneles que se redimensionan y se ocultan, una confirmación antes de perder cambios, y el siguiente inicio continúa donde lo dejaste: la última carpeta, sus pestañas, cada cursor en su sitio (cada carpeta reciente guarda sus propias pestañas; *Continuar donde lo dejaste*, en las preferencias, lo desactiva). Los lugares de las fases siguientes ya están en la ventana, cada uno indicando la fase que lo trae.

### Una interfaz hecha para las jornadas largas

VYRON es su propio editor: no necesita ningún otro programa ni importa nada de otro. Su interfaz está pensada para quienes pasan el día frente a una pantalla.

- **Islas**: el explorador, el editor y los paneles flotan sobre un fondo más oscuro, con esquinas redondeadas y bordes suaves; las barras de título y de estado se funden en él, para que solo destaque el código.
- **35 temas**, cada uno con sus 37 colores de código, para elegir desde la pantalla de bienvenida (filtro Todos, Oscuros, Claros):
  - los de VYRON: Dark, Light (sobre papel cálido), **Ember** (cálido, con poca luz azul, para la noche), Aurora, **Abyss** (las profundidades, azul y en calma), **Nebula** (violeta y rosa), **Sylve** (un bosque de noche), **Dune** (arena y terracota, claro), **Sakura** (rosa pálido, claro), **Nuit** (azul tinta y luna de plata), **Aube** (un cielo melocotón, claro), **Néon** (letreros rosa, cian y lima sobre negro), **Papier** (tinta negra sobre papel, muy pocos colores, claro), **Forêt** (pinos y hojas de otoño), **Océan** (verde azulado y coral), **Carbone** y **Graphite** (grises neutros, con acento verde azulado o ámbar), **Ardoise** (pizarra azul y lavanda), **Crépuscule** (ciruela y sol poniente), **Givre** (azul pálido, claro), **Contraste** (el contraste más fuerte, para los ojos que lo necesitan), **Volcan** (basalto y lava), **Cacao** (chocolate y caramelo), **Bordeaux** (vino y oro viejo), **Phosphore** (el verde de un terminal antiguo), **Encre** (casi sin colores, para leer de noche), **Prisme** (colores que también distinguen los ojos daltónicos, según la paleta de Okabe e Ito), **Lavande**, **Menthe**, **Corail** y **Brume** (claros);
  - **Ayu** Dark, Mirage y Light, de Ike Ku, y **Dracula**, de Zeno Rocha, con sus colores originales bajo licencia MIT (el aviso está en cada archivo de `themes/`).
  Una prueba comprueba que el texto y cada color de código se leen sobre el fondo de cada tema.
- **Modo concentración** (`Ctrl+Alt+Z`): solo queda el código, en una columna centrada.
- **Editor dividido** (`Ctrl+\`, *Ver › Dividir el editor*): dos lados, cada uno con su desplazamiento, sus cursores y sus bloques plegados, incluso en el mismo archivo; lo que se escribe en un lado aparece al instante en el otro, cuyos cursores siguen el texto. Un clic elige un lado, igual que `Ctrl+1` y `Ctrl+2`; las pestañas, el explorador y los comandos actúan en el lado elegido. `Ctrl+\` de nuevo los une.
- **Asistente** (`Ctrl+L`, la pestaña ✦ del panel derecho): una conversación con el modelo que elijas. Funciona al instante, gratis y sin clave (Pollinations); Ollama y LM Studio lo dejan todo en tu equipo; una veintena de proveedores más están listos (OpenRouter, Groq, Gemini, Mistral, Cerebras, GitHub Models, Hugging Face, Anthropic, OpenAI, DeepSeek…), además de cualquier servidor compatible con OpenAI. Los modelos se leen en directo del proveedor, con los gratuitos marcados; la clave se pega en los ajustes (*Guardar y probar* comprueba que funciona) y se guarda en `keys.toml`, un archivo que solo tú puedes leer, nunca en los ajustes; si no, se lee de la variable de entorno del proveedor (`GROQ_API_KEY`…), y un proyecto no puede redirigir el asistente. El **nivel de reflexión** (Baja, Media, Alta, Extra, Máx) se traduce para cada proveedor, con un nuevo intento sin él si lo rechaza; el **razonamiento** de los modelos que piensan se despliega encima de la respuesta. La selección, o el archivo activo y la línea del cursor, acompaña la pregunta (un clic en su etiqueta la quita); la respuesta se escribe a medida que llega, en Markdown, y cada bloque de código va al cursor o al portapapeles con un clic. No se envía nada hasta que preguntes; *Detener* corta una respuesta, *Reintentar* vuelve a preguntar. Debajo de cada respuesta, los tokens enviados y recibidos, contados por el proveedor (estimados si no los cuenta), y lo que costó; el menú de modelos da el precio de cada uno, por millón de tokens. Con Ollama, los modelos se descargan desde ese mismo menú (algunos buenos modelos propuestos, una barra de progreso, *Detener*) y se eliminan del equipo con la papelera.
- **Editar con el asistente** (`Ctrl+Mayús+I`): selecciona líneas (o nada, para escribir código en el cursor) y di qué cambiar. El cambio se muestra línea a línea, quitadas y añadidas, a medida que se escribe; *Aceptar* (`Ctrl+Intro`) lo pone en el archivo en un solo paso, que un deshacer revierte, *Rechazar* (`Esc`) lo deja todo como estaba.
- **Corregir con la IA** (el botón ✦ delante de cada problema del panel *Problemas*, o el comando, con el cursor en la línea): las líneas del problema que señala el servidor de lenguaje y su mensaje van al asistente; la corrección se muestra línea por línea, para aceptar o rechazar.
- **Agente** (el interruptor *Agente* bajo la pregunta, o *Dar una tarea al agente* en la paleta): trabaja solo en el proyecto, un paso a la vez, con cualquier proveedor, los gratuitos incluidos: recorre, lee y busca en los archivos, los modifica y los escribe, y solo lanza un comando (compilación, pruebas…) con tu permiso, una vez o para toda la tarea. Cada paso se muestra en el panel, su resultado a un clic; el editor sigue los archivos que cambia. Ninguna ruta sale del proyecto, `.git` no se toca, un comando se detiene a los dos minutos. Al final, los archivos modificados, con sus líneas añadidas y quitadas: consérvalos, o deshaz uno, o todos. *Detener* lo interrumpe al instante, con sus cambios guardados para revisarlos.
- **Acciones IA sobre el código** (clic derecho en el editor, o *Herramientas › IA*): **explicar** la selección o el archivo, escribir sus **comentarios de documentación**, escribir sus **pruebas**, hacerlo **más rápido** o **más simple**. Cada cambio se muestra línea por línea antes de aplicarse, como con *Editar con el asistente*.
- **Mensaje de commit por la IA** (el botón ✦ junto a *Confirmar* en el panel Git): se leen los cambios preparados, o todos, y el mensaje se escribe en el idioma y el estilo de tus commits recientes, listo para releer.
- **AI Shell** (*Herramientas › IA › AI Shell*): di lo que quieres hacer («encontrar los archivos de más de 100 MB modificados este mes») y se escribe el comando para tu sistema y tu shell. Antes de ejecutarlo, VYRON dice qué podría romper: archivos borrados recursivamente, permisos de administrador, trabajo sin confirmar perdido, push forzado, script descargado ejecutado, disco escrito, permisos abiertos a todos, datos borrados de una base, procesos detenidos. Un comando arriesgado solo se ejecuta cuando marcas que lo entiendes; también puede ir al terminal sin ejecutarse. *Explicar el terminal* envía sus últimas líneas a la IA, que dice qué pasó y cómo corregir el error.
- **AI Review** (*Herramientas › IA › AI Review*): tus cambios sin confirmar, o toda la rama comparada con `main`, revisados como lo haría un compañero: errores, fallos, casos olvidados, pruebas que faltan, cada observación marcada importante, a corregir o sugerencia, y a un clic de su línea.
- **AI Translate** (clic derecho, o *Herramientas › IA › AI Translate*): el archivo o la selección reescritos en otro de 28 lenguajes, de forma idiomática (tipos, biblioteca estándar, manejo de errores), abiertos en una pestaña nueva junto al original.
- **Sugerencias al escribir** (*Activar o desactivar las sugerencias de la IA*, o las preferencias del asistente): un momento después de la última tecla, el modelo propone la continuación del código, en gris tras el cursor; `Tab` la toma, `Escape` la descarta, y escribir lo que propone conserva el resto. Desactivadas hasta que las actives, ya que el texto alrededor del cursor va al proveedor; *Sugerir lo que sigue (IA)* (`Alt+\`, `Ctrl+\` en Mac) pide una en cualquier momento.
- **Depurador** (menú *Depuración*, `F5`): un clic en el margen (o `F9`) pone un punto de interrupción, que sigue su línea cuando el texto cambia. `F5` guarda, compila lo necesario (Cargo para Rust, el compilador de C para un archivo C o C++) e inicia el programa bajo lldb-dap o GDB (debugpy para Python); se detiene en los puntos de interrupción, la línea se ilumina en el editor y el panel *Depuración* muestra las variables (para desplegar), la pila de llamadas (un clic muestra un marco) y la consola: lo que escribe el programa y expresiones que evaluar. Mientras está detenido, el valor de cada variable se escribe al final de las líneas de la función que la usan (una estructura por sus campos: `a = {x = 1, y = 2}`). `F10`, `F11` y `Mayús+F11` avanzan paso a paso (por procedimientos, por instrucciones, saliendo), `F6` pausa, `Mayús+F5` detiene, `Ctrl+Mayús+F5` reinicia.
- **Vista previa de Markdown** (`Ctrl+Mayús+V`, o el botón arriba a la derecha de un archivo `.md`): el documento maquetado junto a su texto, al día mientras escribes: títulos, listas, tareas, citas y notas de GitHub (`> [!TIP]`), tablas, texto tachado, bloques de código con los colores de su lenguaje. Sigue al cursor; un doble clic en un pasaje lleva el cursor allí; los enlaces abren el navegador, otro archivo o un título del documento.
- **Pausas**: VYRON cuenta el tiempo de trabajo y propone una pausa (cada 50 minutos por defecto, durante 5 minutos, ajustables en *Preferencias → Confort*); durante la pausa, un círculo de respiración y una cuenta atrás. Cada 20 minutos, un aviso para mirar a lo lejos 20 segundos y descansar la vista. Un rato sin tocar nada cuenta como pausa.
- **Una pantalla de bienvenida** con grandes mosaicos (nuevo archivo, abrir una carpeta, abrir un archivo, comandos), las carpetas recientes, los temas y algunos consejos.
- **El logo**: una V dentro de un hexágono, del cian al rosa, sobre una tesela de noche iluminada de violeta y turquesa; es también el icono de la ventana.

### Navegar y buscar

- **Ir al archivo** (`Ctrl+P`): bastan unas letras del nombre, y el nombre del archivo cuenta más que su carpeta. La lista del proyecto se lee en un hilo aparte, sin bloquear nunca la ventana.
- **Ir a la línea** (`Ctrl+G`): `120`, o `120:8` para la columna.
- **Buscar y reemplazar** (`Ctrl+F`, `Ctrl+Alt+F`): una barra sobre el código, cada coincidencia resaltada, un contador («3 de 17»), mayúsculas, palabras completas y expresiones regulares como opciones (`fn (\w+)` reemplazado por `pub fn $1`; una expresión mal escrita dice por qué), `Intro` y `Mayús+Intro` para pasar de una a otra, `F3` y `Mayús+F3` desde el código. *Reemplazar todo* se deshace de una vez.
- **Buscar en el proyecto** (`Ctrl+Mayús+F`): cada archivo se lee en un hilo aparte (hasta 5000 líneas encontradas, sin los archivos binarios, los de más de 4 MB ni las carpetas excluidas), con las mismas opciones, expresiones regulares incluidas (línea por línea). Los resultados se agrupan por archivo, y un clic abre el archivo en la línea correcta.
- **Reemplazar en el proyecto** (`Ctrl+Mayús+H`, o la flecha junto al campo): cada coincidencia aparece tachada, seguida de lo que pasa a ser (`$1` incluido). *Reemplazar todo* pregunta antes; un botón en cada archivo reemplaza solo en ese. Los archivos abiertos cambian en el editor, en un solo paso que deshacer; los demás se escriben enseguida, con su codificación y sus finales de línea. Los archivos abiertos con cambios se buscan tal como están en el editor.
- **Las líneas**: comentar o descomentar (`Ctrl+/`, en el lenguaje del archivo), duplicar (`Ctrl+Mayús+D`), subir o bajar (`Alt+↑`, `Alt+↓`), eliminar (`Ctrl+Mayús+K`).
- **Transformar** (menú Edición o paleta): ordenar líneas de la A a la Z o de la Z a la A, quitar líneas repetidas, unir líneas, pasar a mayúsculas o minúsculas, quitar espacios al final de línea. Sin selección, el orden se aplica a todo el archivo y el cambio de mayúsculas a la palabra del cursor; cada cursor cuenta, y deshaces todo de una vez.
- **Plegado**: una flecha en el margen pliega un bloque (el cuerpo de una función, de una clase, de un bucle…) bajo su primera línea; con llaves, la que cierra se pliega con él (`fn main() { ⋯ }`). `Ctrl+Mayús+[` pliega el bloque del cursor, `Ctrl+Mayús+]` lo despliega (`Cmd+Alt+[` y `Cmd+Alt+]` en macOS); *Plegar todo* y *Desplegar todo* están en *Edición › Plegado*. Las flechas pasan por encima de un bloque plegado, e ir a una línea que oculta lo despliega.
- **Desplazamiento fijo**: al desplazarte, las primeras líneas de los bloques donde estás (`impl`, función, bucle…) se quedan arriba del editor, una cabecera escrita en varias líneas por la primera (`pub fn show(`); un clic lleva allí. Un salto lejano (ir a la línea, una búsqueda) lleva la línea al centro de la vista. Se desactiva en los ajustes (`editor.sticky_scroll`).
- **Varios cursores**: `Ctrl+D` selecciona la palabra y luego añade un cursor en cada una de sus siguientes apariciones; `Ctrl+Mayús+L` las toma todas. `Alt+clic` añade o quita un cursor, `Ctrl+Alt+↑` y `Ctrl+Alt+↓` añaden uno arriba o abajo, `Alt+Mayús+arrastrar` selecciona una columna, `Esc` vuelve a uno solo. Todo lo que se escribe, borra, pega (una línea por cursor cuando el número coincide), comenta o sangra se hace en cada cursor y se deshace de una vez. El menú *Selección* lo reúne todo.

### Git en el editor

- **En el margen**: una barra verde para las líneas añadidas, azul para las modificadas, un triángulo rojo donde se borraron líneas. Al pasar el ratón aparece una explicación; un clic abre una tarjeta con las líneas antiguas, un botón para devolverlas y todas las diferencias. `Alt+F5` y `Alt+Mayús+F5` saltan de un cambio a otro.
- **El autor de la línea**: al final de la línea del cursor, quién la cambió por última vez, cuándo, y el mensaje del commit («Ada, hace 3 días · Corrige el analizador»); una línea cambiada desde entonces muestra «Tú, aún sin confirmar». Al pasar el ratón: el commit, la dirección y la fecha. Git se consulta una vez por commit, y las líneas se siguen a través de lo que escribes. *Preferencias → Editor → Autor de la línea* lo desactiva.
- **La vista Git** (`Ctrl+Mayús+G`): la rama con lo que va por delante (↑) y por detrás (↓), los archivos preparados y los demás. `+` prepara, `−` quita del índice, la flecha descarta los cambios (tras una pregunta). Un clic muestra las diferencias, un doble clic abre el archivo. Se escribe el mensaje y `Ctrl+Intro` confirma (todo, cuando no hay nada preparado); *Modificar la última confirmación* está a una casilla. El botón `?` explica cada paso.
- **Las ramas**: un clic en la rama en la barra de estado las lista, aquí y en los remotos; escribe un nombre que aún no es una rama, y se crea. **Sincronizar**: traer, integrar y enviar desde la cabecera de la vista Git o la paleta, en un hilo aparte; una rama que aún no sigue nada se envía al remoto, y lo sigue desde entonces. Git guarda tus credenciales, como en un terminal.
- **En el explorador**: cada archivo lleva su letra (M modificado, A añadido, U nuevo, D borrado) y su color; una carpeta muestra un punto cuando algo cambió dentro.
- Nada que instalar: VYRON usa el `git` que ya está en el ordenador y propone crear un repositorio cuando la carpeta no tiene.

### El terminal

- **Tu propio shell** (bash, zsh, fish, PowerShell…), abierto en la carpeta del proyecto, en el panel inferior: `` Ctrl+` `` lo muestra o vuelve al código, `` Ctrl+Mayús+` `` abre otro en una pestaña (en los teclados sin acento grave, basta la tecla bajo Esc). Colores, negrita, cursiva, programas a pantalla completa (vim, htop, less), ratón para los programas que lo piden: un terminal completo, con el motor de Alacritty.
- `Ctrl+C` copia la selección, o detiene el programa cuando no hay nada seleccionado; `Ctrl+V` pega. Doble clic: una palabra; triple clic: la línea. La rueda o `Mayús+Re Pág` suben por el historial (10 000 líneas); un botón vuelve abajo.
- **`Ctrl+clic`** en `src/main.rs:12:5` en la salida de un compilador abre el archivo en esa línea; en una dirección, el navegador.
- *Ejecutar la selección en el terminal* envía las líneas elegidas en el editor. Cuando el shell termina, `Intro` inicia otro. El botón `?` lo resume todo.

### Las tareas

- **Lo que el proyecto sabe hacer**, leído de sus archivos: `Cargo.toml` (build, check, test, run, clippy, fmt), los scripts de `package.json` (ejecutados con npm, pnpm, yarn o bun, según el archivo de bloqueo), los objetivos de un `Makefile`, las recetas de un `justfile`, `go.mod`.
- `Ctrl+Mayús+B` compila; *Ejecutar las pruebas* lanza las pruebas; *Ejecutar una tarea…* las lista todas, para elegir escribiendo unas letras; *Repetir la última tarea* vuelve a ejecutar la última.
- Cada tarea se ejecuta en su propia pestaña de terminal, con su nombre, en la carpeta del proyecto; volver a ejecutarla reemplaza esa pestaña en lugar de acumular otras. `Ctrl+clic` en `archivo:línea` en su salida abre ese punto.
- Tus propias tareas se escriben en `.vyron/tasks.toml`, antes que las demás; una tarea del grupo `build` o `test` pasa a ser la de `Ctrl+Mayús+B` o la de las pruebas:

```toml
[[task]]
name = "serve"
command = "cargo run -- --port 8080"
group = "run"   # build, test, run u other
```

### 70 lenguajes

Cada archivo se colorea según su lenguaje, reconocido por su extensión o su nombre (`Dockerfile`, `CMakeLists.txt`, `Jenkinsfile`, `.env.local`): Rust, Python, JavaScript, TypeScript, C, C++, C#, Java, Kotlin, Scala, Groovy, Go, Swift, Objective-C, Dart, PHP, Ruby, Crystal, Elixir, Erlang, Haskell, Elm, OCaml, F#, Gleam, Clojure, Lisp (Common Lisp, Scheme, Racket, Emacs Lisp), Lua, Zig, Odin, Nim, Mojo, Julia, R, Perl, Fortran, Pascal, Ada, COBOL, Visual Basic, Haxe, Solidity, ensamblador, VHDL, Verilog, SQL, Prisma, GraphQL, Protocol Buffers, HTML, XML, SVG, Vue, Svelte, Astro, CSS, Markdown, LaTeX, JSON, YAML, TOML, INI y `.env`, Dockerfile, Makefile, CMake, Nix, Terraform (HCL), Shell, PowerShell, Batch, Vim script, HTTP, RYTHME — y, para juegos, **GDScript** (Godot), **GLSL** (y los shaders de Godot), **HLSL** (Unity, Unreal) y **WGSL** (WebGPU). Palabras clave, tipos, funciones y sus parámetros, cadenas con sus interpolaciones, comentarios de varias líneas, atributos y decoradores tienen cada uno su color, y `Ctrl+/` comenta una línea a la manera del lenguaje. Un bloque de código Markdown toma los colores de su lenguaje.

### Los servidores de lenguaje

Un servidor de lenguaje lee su código como el compilador. VYRON arranca uno por proyecto en cuanto abre un archivo: rust-analyzer para Rust, Pyright para Python, clangd para C y C++, gopls para Go, typescript-language-server para JavaScript y TypeScript, y una veintena más (Java, C#, Kotlin, Swift, PHP, Ruby, Dart, HTML, CSS, JSON, YAML, TOML, Bash, Markdown, Rythme…).

- **Errores en directo**: una onda bajo el texto, el mensaje al final de la línea, el recuento en la barra de estado. El panel *Problemas* (`Ctrl+Mayús+M`) los ordena por archivo; un clic lleva allí. `F8` va al siguiente.
- **Sugerencias** mientras escribe (o `Ctrl+Espacio`), con la documentación al lado; `Intro` o `Tab` inserta, y el primer parámetro queda seleccionado para reemplazarlo. La firma de la llamada aparece con `(`.
- **Ir a la definición**: `F12` o `Ctrl+clic`. **Todos los usos**: `Mayús+F12`. **Renombrar en todas partes**: `F2`. **Formatear**: `Mayús+Alt+F`, o en cada guardado (*Formatear al guardar* en las preferencias; sin servidor listo, el archivo se guarda tal cual). **Ayuda de un símbolo**: deja el ratón sobre un nombre, o `Ctrl+I`.
- **Ir al símbolo** (`Ctrl+R`): las funciones, tipos, campos… del archivo, en su orden y con sangría; escribe unas letras, `Intro` te lleva allí.
- **Esquema** (*Ver › Mostrar el esquema*, en el panel derecho): las funciones, tipos, campos… del archivo en árbol, cada uno con su icono y su línea; el del cursor se resalta y sigue a la vista, un clic lleva allí. Se vuelve a pedir al servidor de lenguaje cuando la escritura hace una pausa. La ruta de navegación termina con los símbolos donde está el cursor (`shop.py › Basket › add`), y un clic en uno lleva allí también.
- **Acciones de código** (`Ctrl+.`): lo que el servidor propone en el cursor o para la selección, primero las correcciones de los problemas: importar un nombre, añadir un `;` que falta, extraer una función, organizar los imports… Sus cambios se aplican, en un solo paso que deshacer en cada archivo.
- **Volver atrás, ir adelante** (`Alt+←`, `Alt+→`; `Ctrl+-`, `Ctrl+Mayús+-` en macOS; o los botones laterales del ratón): después de una definición, un símbolo, una línea, otro archivo, un clic más abajo, vuelves a donde estaba el cursor. Escribir no es un salto.
- Si el servidor de un lenguaje no está instalado, la barra de estado lo dice; un clic muestra qué instalar, con el comando para copiar o ejecutar directamente en el terminal.

### JSON, sin servidor

VYRON lee el JSON por sí mismo, sin instalar nada. Un archivo apretado en una línea (una respuesta de API, un registro) se abre con un aviso: **Formatear** lo despliega, una clave por línea; **Abrir como tabla** lo muestra en el Data Viewer. `Mayús+Alt+F` formatea (las claves en su orden, números y cadenas tal como están escritos, comentarios de `tsconfig.json`, `.jsonc` y ajustes de editores conservados), *JSON: compactar en una línea* lo vuelve a poner en una línea, y deshacer revierte cualquiera de los dos de una vez. Los errores aparecen mientras escribes, en su sitio y en claro: una coma olvidada, `True` o `undefined`, comillas simples, una clave sin comillas, una coma de más, una clave duplicada (un aviso: solo cuenta la última). La ruta de navegación termina con la ruta del valor bajo el cursor (`users[3].address.city`); un clic la copia, como *JSON: copiar la ruta*. Las claves tienen su propio color. Cada archivo conserva su sangría, leída de sus líneas (*Detectar la sangría* en las preferencias).

### Las extensiones

- **El panel Extensiones** (el icono de pieza de puzle, o *Herramientas › Extensiones*): las instaladas, cada una con sus permisos, un interruptor para activarla y un botón para desinstalarla; después el catálogo que trae VYRON (mayúsculas de los identificadores, Base64 / URL / HTML, estadísticas del texto), que se instala en un clic, sin red.
- **Cada extensión es un módulo WebAssembly aislado en un entorno Wasmtime**: ni archivos, ni red, ni reloj, ni procesos; solo lo que sus permisos conceden (leer o modificar el texto del editor, leer los archivos del proyecto, mostrar un mensaje), pedidos antes de instalar. Un presupuesto de cálculo y de memoria la detiene si se desboca.
- **Una huella SHA-256** de cada extensión se guarda al instalarla: si después se modifica en el disco, o se copia sin instalarse, se desactiva y no se ejecuta hasta que se vuelva a instalar.
- **Sus comandos están en la paleta**, sobre la selección, o sobre la palabra del cursor.
- **Instalar desde una carpeta**: un `extension.toml` y su `.wasm`. El SDK oficial en Rust (`crates/vyron-extension-sdk`, sin dependencias) y las extensiones del catálogo (`extensions/`) sirven de ejemplo; `scripts/build-extensions.sh` las compila.

### Code Timeline (fase 9, la primera exclusiva)

`Ctrl+Alt+T` (o clic derecho en una pestaña o en un archivo del explorador) abre la historia del archivo: los commits de Git que lo cambiaron, incluso a través de sus renombres, y cada guardado, conservado en este ordenador (los 60 últimos de cada archivo; *Preferencias › Archivos › Historial local* para prescindir de ello). Todo se alinea, con el tamaño de cada versión encima. Elige una versión con el ratón o con ← → para ver lo que cambió desde entonces, o desde la anterior; «Restaurar esta versión» la devuelve al editor, en un paso que Deshacer quita.

### Dependency Guardian

`Ctrl+Alt+G` (o *Herramientas › Dependency Guardian*) lee los manifiestos del proyecto y sus archivos de bloqueo — Cargo (espacios de trabajo incluidos), npm, Python (`requirements.txt`, `pyproject.toml`, Poetry, uv) y Go — y lista cada dependencia con la versión que de verdad se usa; un clic en su nombre abre el manifiesto en su línea. «Comprobar en línea» pide a los registros (crates.io, npm, PyPI, el proxy de Go) su última versión y a [OSV.dev](https://osv.dev) las vulnerabilidades conocidas de las versiones usadas, con su gravedad y la versión que las corrige. Solo salen nombres y versiones, nunca el código. Una actualización que puede romper el código (`1.x` → `2.0`, `0.3` → `0.4`) aparece en naranja. **Exportar el SBOM** escribe `sbom.cdx.json`, la lista de materiales de software en **CycloneDX 1.6**: cada dependencia con su package URL (`pkg:cargo/…`, `pkg:npm/…`, `pkg:pypi/…`, `pkg:golang/…`) y, tras una comprobación, sus vulnerabilidades conocidas con su arreglo — lista para Dependency-Track, GitHub, GitLab o Grype, y para lo que pide la Cyber Resilience Act europea.

### Code Radar

`Ctrl+Alt+R` (o *Herramientas › Code Radar*) lee todo el proyecto y reúne las notas dejadas en los comentarios — `TODO`, `FIXME`, `HACK`, `XXX`, `BUG` — con quién las escribió y cuándo, según `git blame`; «Las más antiguas» las ordena de la más olvidada a la más reciente. La palabra debe abrir el comentario (`// TODO: …`, `# FIXME …`): una mención en medio de una frase o en una cadena no cuenta. La pestaña **Secretos** busca claves y tokens olvidados en el código (AWS, GitHub, GitLab, Slack, Stripe, Google, OpenAI, Anthropic, Hugging Face, npm…), claves privadas, contraseñas en una dirección o en claro; solo se muestran sus primeros caracteres, y un secreto en un archivo seguido por Git se señala: está en el historial, hay que revocarlo.

### Hotspots

*Herramientas › Hotspots* dibuja el proyecto como un mapa de calor: cada archivo de código es tan grande como su número de líneas, y tan rojo como las veces que cambió en Git durante el periodo elegido (30 días, 90 días, un año). Los archivos se agrupan por carpeta (por crate o paquete en un espacio de trabajo). «Mira aquí primero» ordena los que son a la vez grandes y cambian a menudo: donde se esconden los bugs, y el código que hay que simplificar y probar primero. Un clic abre el archivo.

### Project Graph

`Ctrl+Alt+P` (o *Herramientas › Project Graph*) lee el código — `mod` y `use` en Rust (de un crate del espacio de trabajo a otro también), `import`, `export … from` y `require` en JavaScript y TypeScript, `import` y `from … import` en Python, los paquetes del módulo en Go, `#include "…"` en C y C++ — y dibuja el proyecto como un grafo: cada archivo es un punto, tan grande como sus líneas, coloreado según su carpeta, unido a los archivos que usa. Las fuerzas lo colocan solas; arrastra para moverte, usa la rueda para hacer zoom. Elegir un archivo (clic o búsqueda) muestra lo que usa y quién lo usa; un doble clic lo abre. «Carpetas» agrupa el grafo por carpeta. Los ciclos de imports (en JavaScript, TypeScript, Python, Go y C, donde causan problemas) se listan y se dibujan en rojo.

### Project Memory

`Ctrl+Alt+M` (o *Herramientas › Project Memory*) guarda lo que el equipo debe saber del proyecto: notas, decisiones y avisos, para todo el proyecto o anclados a una línea del código (`Ctrl+Alt+K` ancla una nota a la línea del cursor). Una entrada anclada se muestra al final de su línea; un clic la abre. Sigue su línea cuando escribes encima, y la vuelve a encontrar por su texto cuando el archivo cambió en otro sitio. Todo se escribe en `.vyron/memory.json`, legible, para hacer commit y compartirlo; el archivo se vuelve a leer cuando cambia (después de un `git pull`). El asistente y el agente leen las decisiones y los avisos antes de responder.

### Visual Pipeline

*Herramientas › Visual Pipeline* lee la integración continua del proyecto — los workflows de GitHub Actions (y los de Forgejo y Gitea, escritos igual) y `.gitlab-ci.yml` — y la dibuja como grafo: cada job es una tarjeta, con dónde se ejecuta y su matriz (`×5`), unida a los jobs que espera (`needs`, o los stages de GitLab, una columna por stage). Elegir un job muestra sus pasos, su condición (`if`, `rules`), el workflow al que llama; «Abrir en el archivo» va a su línea.

Para un repositorio de GitHub, la ventana muestra también la última ejecución del workflow en la rama actual: cómo fue, su commit, un enlace a GitHub, y en cada tarjeta cómo fue el job (la peor de las ejecuciones de su matriz) y cuánto duró; el panel del job lista cada ejecución con un enlace a su registro. Mientras se ejecuta, se vuelve a leer cada 30 segundos. Los repositorios públicos no necesitan nada; para uno privado, define `GITHUB_TOKEN` (o `GH_TOKEN`) antes de abrir VYRON.

### Regex Lab

*Herramientas › Regex Lab* prueba una expresión regular mientras la escribes, en la selección o en el archivo abierto (o cualquier texto pegado): las coincidencias se resaltan en el texto, cada una se lista con su línea, su columna y sus grupos (con nombre o no, y los que no participaron), y un reemplazo (`$1`, `${nombre}`) se previsualiza sobre todo el texto. Las opciones `i`, `m`, `s` y `x` son botones. La pestaña *Explicación* lee la expresión pieza a pieza, en palabras («grupo de captura 1 «year»: exactamente 4 veces: un dígito»); la pestaña *Código* la escribe para Rust, JavaScript y Python, lista para copiar. *Buscar en el archivo* la pasa a la barra de búsqueda, con sus opciones. La sintaxis es la de la búsqueda de VYRON (el crate `regex`): sin lookaround ni referencias hacia atrás, a cambio de una búsqueda en tiempo lineal, sea cual sea el texto.

### Cliente HTTP

Los archivos `.http` y `.rest` —el formato de REST Client y de los IDE de JetBrains— se colorean, y cada petición tiene una pastilla **Enviar** al final de su línea (o `Ctrl+Alt+Intro` en el cursor). La respuesta aparece en la pestaña **HTTP** del panel inferior: su estado, su duración y su tamaño, el cuerpo (JSON sangrado y coloreado), las cabeceras, la petición tal como salió; se copia, se abre en una pestaña, se reenvía o se copia como comando `curl`. Las peticiones enviadas quedan en una lista.

Las variables (`@host = …`, `{{host}}`) se rellenan, igual que los entornos de `http-client.env.json` (con `http-client.private.env.json` encima, para los secretos que se quedan fuera de Git; `$shared` en todos), `{{$uuid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt 1 100}}`, `{{$processEnv NOMBRE}}`, y un cuerpo leído de un archivo (`< ./cuerpo.json`, o `<@` para rellenar sus variables). Una petición puede usar la respuesta de otra, nombrada con `# @name login`: `{{login.response.body.$.token}}`, `{{login.response.headers.Location}}`. Si aún no se envió, sale primero.

### Code Tours

`Ctrl+Alt+O` (o *Herramientas › Code Tours*) lista los recorridos guiados del proyecto: paseos por su código, paso a paso, para recibir a alguien nuevo o explicar cómo funciona una función. Seguir un recorrido abre el archivo de cada paso, selecciona su línea y muestra en una tarjeta sobre el editor lo que hay que saber (en Markdown), con el progreso, *Anterior* y *Siguiente*. Para escribir uno, dale un título, pon el cursor en una línea y añádela (`Ctrl+Alt+J`), con un título y una descripción; un paso se edita o se elimina durante el recorrido. Los recorridos se escriben en `.tours/`, en el formato de CodeTour (los de `.vscode/tours/` también se abren), para compartirlos con Git; cada paso guarda el texto de su línea y la vuelve a encontrar cuando el código se movió encima.

### Performance Observatory

`Ctrl+Alt+E` (o *Herramientas › Performance Observatory*) ejecuta un comando del proyecto — su compilación, sus pruebas, un script; se proponen las tareas detectadas — y lo mide con todos los procesos que inicia, cuatro veces por segundo: el procesador (en porcentaje de un núcleo) y la memoria, dibujados en curvas durante la ejecución, lo que se lee y escribe en el disco, y al final las operaciones más costosas, con su tiempo de procesador, su memoria máxima y el momento en que se ejecutaron (en una compilación de Rust, cada `rustc` y el crate que compila). Cada ejecución se compara con la anterior del mismo comando (`+12 %` de duración, `−5 %` de tiempo de procesador…), y las ejecuciones de la sesión siguen a mano. *Detener* interrumpe el comando y todo lo que inició.

### Build Flow

`Ctrl+Alt+U` (o *Herramientas › Build Flow*) dibuja una compilación de Rust en una línea de tiempo: cada crate en su línea, el análisis en claro y la generación de código en oscuro, los scripts de compilación en naranja, y debajo cuántos crates se compilaban en paralelo (y los que estaban listos, pero esperaban una tarea libre). La **ruta crítica** — la cadena de crates que decide la duración total — se rodea en rojo. Al hacer clic en un crate se ve qué esperaba, qué permitió empezar, la cadena que lleva a él y el tiempo que esperó una tarea libre. Unas pistas dicen cómo compilar más rápido: el crate que conviene dividir, la generación de código que domina, los scripts de compilación demasiado largos, las tareas de Cargo inactivas. Compila desde la ventana (debug, release o pruebas, con `--timings`), o abre el último informe de `cargo build --timings` del proyecto o de su workspace.

### Parallel Workspaces

`Ctrl+Alt+W` (o *Herramientas › Parallel Workspaces*) mantiene varias ramas del proyecto abiertas en paralelo, cada una en su propia carpeta (un worktree de Git): una función en curso, una corrección urgente, una revisión. Cada espacio de trabajo conserva **sus propias pestañas**: al cambiar de espacio se abre su carpeta y vuelven los archivos que tenías abiertos allí, sin guardar cambios aparte ni recompilarlo todo — cada carpeta conserva su propio `target/`. Su tarjeta dice lo que contiene: archivos modificados, commits por delante y por detrás, último commit. Escribe un nombre de rama para crear un espacio (una rama nueva a partir de la que elijas, o una existente), junto al proyecto con el nombre `proyecto-rama`. ¿Archivos sin guardar? VYRON te propone guardarlos antes de cambiar. Eliminar un espacio borra su carpeta; la rama se queda.

### Knowledge Map

`Ctrl+Alt+H` (o *Herramientas › Knowledge Map*) muestra quién conoce qué parte del código, según las líneas que cada persona escribió o cambió en Git — al cabo de un año cuentan la mitad. El proyecto se dibuja como un mapa, cada archivo del color de la persona que mejor lo conoce, pálido cuando ese conocimiento está repartido. Al lado: el **bus factor** (cuántas personas tendrían que irse para que más de la mitad de los archivos no los conozca nadie), los archivos que solo conoce una persona, aquellos cuyo conocimiento se **fue** con personas que no han hecho commits en seis meses (rodeados de rojo), y quién conoce el archivo abierto en el editor: a quién preguntar. Haz clic en una persona para resaltar todo lo que conoce.

### Log Lens

`Ctrl+Alt+L` (o *Herramientas › Log Lens*) hace legible un archivo de log: cada entrada con su nivel, su hora y su mensaje, tanto si el log está escrito en texto, en líneas JSON o en pares `clave=valor`; las trazas de pila se quedan con la entrada a la que pertenecen. Un histograma muestra las entradas en el tiempo, coloreadas por nivel — un incidente salta a la vista; haz clic en una barra para quedarte solo con su periodo. Filtra por nivel o por texto, y agrupa los **mensajes parecidos**: con los números, identificadores, direcciones y valores entre comillas apartados, las diez mil líneas de un log se convierten en los pocos mensajes que se repiten, los más frecuentes primero. **Seguir** lee lo que el archivo va ganando, como `tail -f`. Una entrada se abre en el editor en su línea. Log Lens abre el log del editor, o encuentra los archivos `.log` del proyecto.

### Data Viewer

`Ctrl+Alt+D` (o *Herramientas › Data Viewer*) muestra un archivo CSV, TSV, JSON o JSON Lines como una tabla — miles de filas se desplazan sin esperar. El separador y la cabecera se adivinan, cada columna recibe su tipo (números, fechas, sí/no, texto). Haz clic en el nombre de una columna para ordenarla, los números como números (`1 200,50` y `1,200.50` incluidos), y ver lo que contiene: celdas llenas, valores distintos, rango, media, distribución de los números y valores más frecuentes. Filtra las filas por texto; haz clic en una celda para leerla entera y copiarla. El JSON que no es una tabla se muestra como árbol, cada valor con su ruta (`$.server.hosts[1]`) para copiar. El GeoJSON muestra las propiedades de sus elementos.

### Env Inspector

`Ctrl+Alt+V` (o *Herramientas › Env Inspector*) pone lado a lado los archivos `.env` del proyecto — `.env`, `.env.local`, `.env.production`, `.env.example`… — y las variables que lee su código (Rust, JavaScript, TypeScript, Python, Go, Ruby, PHP, Java, C#, shell, Docker Compose). Dice lo que falla, lo más grave primero: un `.env` que Git no ignora, claves del ejemplo que faltan en un archivo, variables leídas por el código y definidas en ninguna parte, variables que ya ningún código lee, `${REFERENCIAS}` a nada, claves definidas dos veces, comillas nunca cerradas. Cada hallazgo trae su corrección cuando es segura: añadir el archivo a `.gitignore`, añadir las claves que faltan con los valores del ejemplo, crear un `.env.example` a partir de las claves usadas. Los secretos (claves, tokens, contraseñas) quedan ocultos hasta que pidas verlos; haz clic en una clave para ver cada uno de sus valores y cada línea de código que la lee.

### Work Journal

`Ctrl+Alt+A` (o *Herramientas › Work Journal*) lleva el diario de tus días, anotado mientras trabajas y guardado en tu ordenador — no se envía nada a ninguna parte. Cada minuto dedicado a modificar un archivo, cada guardado, cada tarea lanzada, tus notas y tus commits de Git (los firmados con tu dirección, en todas las ramas). Las cuatro últimas semanas se muestran con una barra por día; haz clic en una para ver su tiempo de edición, su primer y su último minuto, los archivos en los que más tiempo pasaste, sus commits, sus tareas y sus notas, con los días seguidos. El resumen del día se escribe solo — lo que hiciste la última vez, y luego hoy con tus notas — listo para pegar en el canal del equipo; *Copiar la semana* da la semana en Markdown. Desmarca *Anotar mi actividad* para parar, u *Olvidarlo todo* para borrarlo.

### Code Playground

`Ctrl+Alt+X` (o *Herramientas › Code Playground*) prueba un trozo de código al instante, sin crear un proyecto ni un archivo — Python, JavaScript, TypeScript, Rust, Go, Ruby, PHP, shell, C, C++, Java, C#, Swift, Dart o Rythme, con el programa ya instalado en el ordenador (la lista dice cuáles faltan). `Ctrl+Intro` lo ejecuta: lo que muestra, sus errores, su código de salida y su duración (y el tiempo de compilación) aparecen al lado, y las líneas señaladas por los errores se marcan en el código. Dale una entrada que leer, deja que se vuelva a ejecutar mientras escribes, detenlo si dura demasiado (tiempo máximo a tu elección; los programas que lanzó también se detienen). Abierto con texto seleccionado, toma ese texto y su lenguaje; *Abrir en una pestaña* convierte la prueba en un documento. Cada lenguaje guarda su último intento de una vez para otra.

### Unicode Guard

`Ctrl+Alt+I` (o *Herramientas › Unicode Guard*) lee todo el proyecto en busca de los caracteres que no son lo que parecen. Los controles bidireccionales (*Trojan Source*: el código mostrado no es el que se ejecuta) son críticos; los caracteres invisibles (espacio de ancho cero, uniones, guion suave…) y las letras cirílicas o griegas metidas en una palabra latina (una `а` cirílica en `pаssword`) son altos; los espacios de no separación o tipográficos y los caracteres de control son bajos. Cada hallazgo muestra su lugar, su punto de código y su nombre, y su línea con el carácter hecho visible; un clic abre el archivo ahí. *Corregir* quita el carácter o escribe la letra correcta o un espacio normal, para un hallazgo, un archivo o todos; los archivos abiertos con cambios sin guardar no se tocan. El texto escrito en cirílico o griego, una marca de orden de bytes al inicio de un archivo y los emojis compuestos no se señalan.

### Test Radar

`Ctrl+Alt+Q` (o *Herramientas › Test Radar*) lanza los tests del proyecto con el comando que encuentra (`cargo test`, `pytest`, `go test`, Jest, Vitest) o el tuyo, y los lee mientras pasan. Cada ejecución se guarda en tu ordenador (las 60 últimas): una franja las muestra, en verde lo que pasó y en rojo lo que falló, y cada test tiene su historial en puntos. Señala el test que **acaba de romperse**, el **inestable** (pasó y falló con el mismo código —mismo commit, mismos cambios— o cambia sin parar) y los **más lentos** (duración mediana, con pytest, Go, Jest y Vitest). Elige un test para ver cuántas veces falló y su último fallo; un clic en un `archivo:línea` del fallo lo abre en el editor. Si el comando no da ningún test (el proyecto no compila), se muestra el final de su salida.

### Color Studio

`Ctrl+Alt+C` (o *Herramientas › Color Studio*) reúne en una paleta todos los colores escritos en el código del proyecto: `#hex`, `rgb()` y `hsl()` en hojas de estilo, componentes (Vue, Svelte, JSX…) y código, y `from_rgb()` en Rust; los identificadores como `#main` y los números de incidencia como `#123` no se toman por colores. Ordena la paleta por uso o por tono; elige un color para ver dónde está escrito (un clic abre el archivo), su valor en hex, rgb y hsl para copiar, y su contraste sobre blanco, sobre negro o con otro color de la paleta, calificado **AAA**, **AA**, **AA texto grande** o **insuficiente** según las WCAG. Los colores **casi iguales** (ΔE menor que 3: el ojo no los distingue) se señalan y se fusionan con un clic, cada uno reescrito como estaba; los valores que una **variable CSS** ya nombra pueden escribirse `var(--nombre)` en las hojas de estilo. La pestaña **Contraste** lista las reglas CSS que escriben texto sobre un fondo (variables resueltas), la más difícil de leer primero, con una vista previa. *Copiar la paleta como variables CSS* da un `:root { … }`. Los archivos abiertos con cambios sin guardar no se tocan.

### Changelog Writer

`Ctrl+Alt+Y` (o *Herramientas › Changelog Writer*) lee los commits desde la última etiqueta de Git (o la que elijas, o desde el primer commit) y los ordena en las partes de un registro de cambios: cambios incompatibles, añadido, corregido, rendimiento, cambiado, eliminado, seguridad, obsoleto, documentación, dependencias. Entiende los commits convencionales (`feat:`, `fix(ámbito):`, `feat!:`, `BREAKING CHANGE`); los demás se ordenan por su primera palabra, en español, inglés o francés (*Añade…*, *Fix…*, *Corrige…*); el mantenimiento (tests, CI, tareas) se deja fuera salvo que lo marques. Desmarca un commit para dejarlo fuera. La **próxima versión** se deduce según el versionado semántico (algo se rompe: mayor, o menor antes de 1.0; novedades: menor; correcciones: parche) y se puede cambiar. El Markdown sigue *Keep a Changelog*, con el ámbito en negrita, enlaces a los commits y a las incidencias citadas (`#12`) en GitHub, GitLab o Codeberg, y los colaboradores; cópialo o añádelo arriba de `CHANGELOG.md` (bajo una parte *Unreleased* si la hay).

### Repo Weight

*Herramientas › Repo Weight* (o la paleta de comandos) muestra lo que hace pesado el repositorio Git contando **todo su historial**: un archivo borrado hace dos años todavía lo descarga cada clon. Ves lo que ocupa `.git`, lo que ocupan todas las versiones de todos los archivos, lo que aún pesan los borrados, los objetos sueltos; luego los archivos más pesados con todas sus versiones, el commit que los añadió y el que los borró (filtros: borrados, binarios, generados), y lo que pesa cada tipo de archivo y cada carpeta. Los **consejos** dicen qué hacer y cuánto se puede ganar: reescribir el historial para los archivos grandes borrados (`git filter-repo`), sacar un `node_modules` o `target` commiteado, poner los binarios grandes en Git LFS, sacar del índice lo que `.gitignore` excluye, comprimir los objetos con `git gc`, que se lanza desde la ventana y dice cuánto ganó. Los comandos que reescriben el historial se copian, nunca se lanzan por ti.

### Port Monitor

*Herramientas › Port Monitor* (o la paleta de comandos) lista los puertos TCP que escuchan en este ordenador, con el proceso detrás de cada uno (nombre, pid, línea de comandos, carpeta, memoria, cuánto tiempo lleva) y lo que responde por HTTP (estado, servidor, título de la página: Vite, Next.js, nginx…). Los puertos del proyecto (lanzados en su carpeta o desde VYRON) van primero; los **abiertos a la red**, y no solo a este ordenador, se señalan. Los puertos que piden los archivos del proyecto (`.env`, `docker-compose.yml`, scripts de `package.json`, `vite.config`, `application.properties`, `launchSettings.json`…) se comparan con los ya ocupados: un **conflicto** dice qué proceso ocupa el puerto, abre la línea que lo pide y busca el siguiente puerto libre (copiado). Abre un puerto en el navegador, copia su dirección, detén su proceso (tras confirmar). En directo, la lista se actualiza sola. Linux lee `/proc`, macOS `lsof`, Windows `netstat`.

### Database Studio

*Herramientas › Database Studio* (o la paleta de comandos) abre las bases de datos del proyecto sin salir del editor: los archivos **SQLite** que encuentra en el proyecto (por su cabecera, sea cual sea su nombre) y las direcciones `postgres://`, `mysql://` y `mariadb://` de sus archivos `.env`, o cualquier base que escribas: un archivo o un servidor **PostgreSQL** o **MySQL / MariaDB**. A la izquierda, las tablas y vistas con su número de filas. **Datos**: las filas en páginas de 200, filtradas con una condición `WHERE`, ordenadas haciendo clic en una columna; doble clic en una celda para cambiarla, clic en el número de una fila para borrarla, y luego aplícalo todo **en una sola transacción**: el SQL se muestra antes y nada queda a medias si la base lo rechaza (clave foránea, restricción). **Estructura**: columnas, tipos, claves primarias y foráneas, índices. **SQL**: un editor con historial (`Ctrl+Intro`), varias sentencias a la vez, resultados exportados en CSV, JSON o `INSERT`, y el **plan de ejecución** con las tablas leídas enteras señaladas. **Relaciones**: las tablas y sus claves foráneas dibujadas. La **IA** escribe el SQL a partir de una frase (con el esquema de la base), explica una consulta y dice por qué es lenta y qué índice crear. **Solo lectura** está marcada al empezar, la forma segura de mirar una base de producción; una sentencia que tocaría todas las filas (`UPDATE` o `DELETE` sin `WHERE`) o destruiría datos (`DROP`, `TRUNCATE`) pide confirmación. Las contraseñas se ocultan dondequiera que se muestra una dirección. La conexión a un servidor se **cifra (TLS)** siempre que este lo permite, y su certificado se verifica siempre que es posible; el estado real (*cifrada, servidor verificado*, *cifrada, servidor sin verificar* o *sin cifrar*) se pregunta al servidor y se muestra junto a la dirección. `?sslmode=require` rechaza toda conexión en claro, `?sslmode=verify-full` toda conexión sin verificar, `?sslmode=disable` desactiva el cifrado, y `?sslrootcert=/ruta/ca.pem` verifica el servidor con la autoridad de tu proveedor (RDS, Azure, Aiven…). PostgreSQL, MySQL y MariaDB se prueban en cada cambio contra servidores reales, cifrado incluido.

**Comparar** pone el esquema frente a otra base (desarrollo contra producción, antes y después de una rama, e incluso SQLite contra PostgreSQL): las tablas, columnas, tipos, `NULL`, valores por defecto e índices que difieren, y la **migración SQL** que lleva una a la otra, escrita para su motor, con cada cambio que pierde datos señalado; se copia, o se abre en la pestaña SQL para revisarla y ejecutarla. La otra base solo se abre en solo lectura. **Auditoría** lee 200 filas de cada tabla (o 2 000, 20 000, o todas, a tu elección) y encuentra los **datos personales** según el RGPD (correos, teléfonos, direcciones IP), las **contraseñas en claro** o con hash MD5 o SHA, los **números de tarjeta** (verificados con Luhn), los IBAN y los **tokens guardados tal cual**, una conexión con todos los permisos, una conexión sin cifrar o un servidor sin verificar, las tablas sin clave primaria y las claves foráneas sin índice, cada uno con su gravedad y su corrección, con los valores siempre ocultos; nada sale de la máquina, salvo si preguntas a la **IA** cómo proteger los datos (hash, cifrado, un rol con permisos limitados, plazo de conservación), y entonces solo recibe el informe oculto.

### Security Scanner

*Herramientas › Security Scanner* (o la paleta de comandos) busca las debilidades del código del proyecto, con reglas para Python, JavaScript y TypeScript, PHP, Ruby, Go, Rust, Java, Kotlin, C#, plantillas HTML, Dockerfile, archivos `.env` y workflows de GitHub Actions: **inyecciones** (SQL construido con cadenas, comandos pasados a un shell, `eval`), HTML escrito sin escapar (XSS), **deserializaciones** peligrosas (`pickle`, `yaml.load`, `BinaryFormatter`…), **criptografía débil** (MD5, SHA-1, ECB, DES, RC4) y azar predecible para tokens, certificados TLS sin verificar, **JWT** aceptados sin firma, CORS abierto a todos, cookies sin `Secure`/`HttpOnly`, CSRF desactivado, rutas y direcciones tomadas de la petición (path traversal, SSRF, redirección abierta), entidades externas XML, `curl … | sh`, contenedores como root o sin fijar, títulos de tickets inyectados en los workflows y **secretos** escritos en el código. También se lee **la infraestructura como código**: en Docker Compose y Kubernetes, contenedores privilegiados, el socket de Docker montado, la red o los procesos del anfitrión compartidos, root o escalada de privilegios, bases de datos publicadas en todas las interfaces, imágenes sin versión y contraseñas en claro; en Terraform, entradas abiertas a `0.0.0.0/0`, buckets y bases públicos, cifrado desactivado; en GitHub Actions, permisos `write-all`, actions de terceros sin fijar a un commit, secretos mostrados en los registros y el código de una pull request obtenido por `pull_request_target`. Cada problema indica su **CWE** (un clic la abre), su categoría del **OWASP Top 10** y cómo corregirlo; una **puntuación de A a F** resume el proyecto, y los tests y ejemplos cuentan menos; la lista se filtra por gravedad, categoría, archivo o regla. La **IA** explica un problema en su contexto (problema real o falso positivo) o **propone un arreglo**, mostrado como diferencias y aplicado solo si tú lo decides. El informe se guarda en **SARIF** (`security.sarif`, para GitHub Code Scanning, GitLab, Azure DevOps) o se copia en Markdown. Un comentario `nosec`, `NOSONAR` o `vyron-ignore` ignora una línea.

### Decoder

*Herramientas › Decoder* quita una a una, y solo, las capas de codificación de un texto pegado: codificación URL, **Base64** y Base64URL, hexadecimal, entidades HTML, escapes Unicode (`\u0041`, `\x41`). Cada capa se copia o pasa a ser la nueva entrada, y el texto se codifica en cada uno de esos formatos. Un **JSON Web Token** encontrado en cualquier parte del texto (una cookie, una cabecera `Authorization`, una URL) se lee: cabecera, claims, fechas, y se señala lo que falla (sin firma, caducado, aún no válido, sin caducidad, secreto compartido entre servicios). Se reconoce un **hash** (MD5, NTLM, SHA-1, SHA-256, SHA-512, bcrypt, Argon2, scrypt, crypt, PBKDF2) con lo que vale para guardar contraseñas, un número de 10 o 13 cifras se lee como fecha y se calculan los MD5, SHA-1, SHA-256 y SHA-512 del texto. Todo se calcula en tu máquina; solo el botón **Explicar (IA)** envía el texto al modelo, que dice qué contiene, si expone información sensible y cómo protegerlo.

### Web Security Check

*Herramientas › Web Security Check* carga una vez la dirección de un sitio tuyo, como un navegador, siguiendo sus redirecciones; no se envía nada más que una visita normal, y funciona en `localhost` durante el desarrollo. Comprueba **HTTPS** y la redirección desde `http://`, **HSTS** y su duración, la **Content-Security-Policy** y sus debilidades (`'unsafe-inline'` sin nonce, `'unsafe-eval'`, fuentes demasiado amplias, `object-src` abierto, Report-Only), la protección contra el enmarcado (`frame-ancestors` o `X-Frame-Options`), `nosniff`, `Referrer-Policy`, `Permissions-Policy`, `Cross-Origin-Opener-Policy`, **CORS** (¿se acepta un origen desconocido, con credenciales?), los indicadores `Secure`, `HttpOnly` y `SameSite` de cada **cookie** (más estricto para las cookies de sesión) y las **versiones** que revela el servidor. Una **puntuación de A a F** lo resume, y la **configuración que lo corrige** se escribe para nginx, Apache, Caddy, Express (helmet) o un archivo `_headers` (Netlify, Cloudflare Pages), adivinando el servidor por la respuesta. La **IA** explica a qué expone cada problema y en qué orden corregirlo. Comprueba solo sitios que gestionas o que tienes derecho a probar.

### Secret History

*Herramientas › Secret History* lee **cada commit del historial de Git**, en todas las ramas, y encuentra las claves, tokens y contraseñas que un commit añadió alguna vez — sobre todo los **borrados del código desde entonces**, que siguen en cada clon y cada fork y hay que revocar, no solo borrar. Cada secreto muestra qué es (clave de AWS, token de GitHub, clave privada…), solo sus primeros caracteres, el archivo, la línea y el commit que lo trajo (autor, fecha, resumen); un clic lo abre si sigue en el código. **La IA** explica cómo revocar y sustituir cada clave en su servicio y revisar sus registros, y el **plan de limpieza** (`git filter-repo --replace-text` y luego un push forzado) se copia con un clic.

### Threat Model

*Herramientas › Threat Model* hace el trabajo de un taller de seguridad en un minuto: VYRON resume el proyecto — lenguajes, manifiestos, contenedores, las **rutas** que sirve (Express, Flask, FastAPI, Django, Spring, Laravel, actix, Rocket, Go…), los archivos que tocan la autenticación, las sesiones, las subidas, el sistema o la criptografía, y lo que encontró el Security Scanner — con los **valores secretos ocultos**, y **la IA** escribe su modelo de amenazas **STRIDE**: cada amenaza con su parte del sistema, su gravedad y una **defensa** concreta, que lleva a su línea cuando se nombra un archivo. Una cuadrícula muestra las seis familias (un clic aísla una), se puede releer lo enviado y **THREAT_MODEL.md** se guarda como lista de control del equipo.

### Game Studio

*Herramientas › Game Studio* reconoce el motor del proyecto — **Godot**, **Bevy**, **macroquad**, **LÖVE**, **Phaser**, **Pygame**, **Unity** o **Unreal** — y lanza el juego en el terminal con un botón (o abre el editor del motor). Las **escenas** de un proyecto Godot se leen como árboles de nodos, con su tipo, su script (un clic lo abre) y las escenas que instancian; se listan las acciones de entrada de `project.godot`. Los **recursos** — imágenes, sonidos, modelos 3D, fuentes, mapas — se muestran con su peso, sus píxeles y una miniatura; los que no aparecen en ningún script ni escena se marcan **sin usar**. El **animador de sprite sheet** reproduce una hoja en cuanto indicas sus columnas y filas, a la velocidad elegida, sin lanzar el juego. **Juego nuevo** escribe un pequeño juego de plataformas completo (correr, saltar, atrapar estrellas) para Godot 4, macroquad, LÖVE, Phaser 4 con Vite o pygame-ce, listo para lanzar, y lo abre. La **diseñadora de juegos IA** conoce el motor, las escenas, los scripts y los recursos: describe una mecánica (un doble salto, enemigos que patrullan, una tabla de récords) y la escribe en el lenguaje del motor, guardada como archivo del juego con un clic; también propone ideas, mejora la sensación de juego y planifica los niveles.

### Neovim, si lo quieres

VYRON tiene su propio editor y no propone nada más por sí mismo. Pero si vives en Neovim, **Preferencias › Neovim › Editar con Neovim** (o `Ctrl+Alt+N`) sustituye el editor por **tu** Neovim, como hace Neovide:

- **Todos tus plugins**: VYRON lanza tu `nvim` (`nvim --embed`) con tu configuración (`init.lua`, lazy.nvim, Telescope, LSP, Treesitter, cmp…), la misma que en Neovide y el terminal; `NVIM_APPNAME` elige otra. Los plugins tienen el portapapeles (`"+y`, `unnamedplus`) sin `xclip` ni `pbcopy`, y los eventos `FocusGained` / `FocusLost`.
- **Tan fluido como Neovide**: cada ventana de Neovim es una cuadrícula propia (`ext_multigrid`); se desliza al desplazarse, se mueve con suavidad cuando cambia la disposición, y las ventanas flotantes de los plugins pasan por encima con sombra (y la transparencia de `winblend`).
- **El cursor**: cuatro esquinas tiradas por muelles, las de delante más rápido: se estira en una estela; efectos `railgun`, `torpedo`, `pixiedust`, `sonicboom`, `ripple` y `wireframe`.
- **Compatible con Neovide**: `g:neovide` se define antes de tu configuración, y se aplican los ajustes `g:neovide_*` que da (`neovide_scroll_animation_length`, `neovide_cursor_animation_length`, `neovide_cursor_trail_size`, `neovide_cursor_vfx_mode`, `neovide_floating_shadow`, `neovide_padding_*`, `neovide_scale_factor`, `neovide_fullscreen`, `neovide_hide_mouse_when_typing`…), igual que `guifont` y el `config.toml` de Neovide (fuente, `neovim-bin`).
- **Todo lo que hace Neovide**: un Neovim ya lanzado en otro sitio (`nvim --listen`, un socket o `host:puerto`, como `neovide --server`: salir solo se desconecta), Neovim dentro de WSL en Windows (`neovide --wsl`), los comandos `:NeovideFocus` y `:NeovideConfig` y la API `neovide.quit` / `neovide.focus_window` / `neovide.set_ime`, `neovide_theme` (`auto` sigue el aspecto de VYRON), `neovide_profiler`, `neovide_refresh_rate`, `neovide_no_idle`, `neovide_scroll_animation_far_lines`, `neovide_input_ime`, `'mousemoveevent'` para las ventanas emergentes de los plugins, y cada familia de `guifont` y `guifontwide` como respaldo. Lo que egui aún no sabe dibujar: ligaduras, emoji en color, desenfoque detrás de las flotantes y transparencia de la ventana.
- **Dentro de VYRON**: el explorador abre los archivos en Neovim y sigue su búfer actual, la barra de estado muestra su modo, y cerrar la ventana deja que Neovim pregunte qué hacer con los búferes sin guardar.

### Ayuda por todas partes

- **`F1` abre la guía**: cada función explicada con sencillez, tema por tema (primeros pasos, escribir, varios cursores, buscar, entender el código, Git, terminal, comodidad), con los atajos tal como están configurados en tu ordenador y un botón «Probar» en cada línea.
- **Todos los atajos**, con búsqueda por nombre o por tecla («F2», «renombrar»).
- Burbujas de ayuda en los botones, explicaciones en los paneles vacíos, consejos en la pantalla de inicio y un recordatorio «F1: ayuda» en la barra de estado.

### Los colores del código

El código se colorea para 23 lenguajes (Rust, Python, JavaScript / TypeScript, C / C++ / C#, Java, Kotlin, Swift, Dart, Go, PHP, Ruby, HTML, CSS, SQL, TOML, JSON, YAML, Markdown, shell, RYTHME…), en JetBrains Mono, con **37 tipos de colores**: palabras clave que declaran y que dirigen, funciones donde se definen y donde se llaman, métodos, campos, claves de JSON, YAML y TOML, parámetros, variables nuevas, espacios de nombres, constantes, números, escapes e interpolaciones dentro de las cadenas (`{nombre}`, `${a}`, `$x`, `#{a}`, `%d`), documentación, `TODO` y enlaces en los comentarios, macros, atributos, tiempos de vida, etiquetas, y paréntesis coloreados según su profundidad. Los comentarios, la documentación y los parámetros van en cursiva. En Markdown, los bloques de código toman los colores de su lenguaje.

Cada tema puede cambiar cada uno de estos colores en su tabla `[syntax]` (`keyword`, `function_definition`, `parameter`, `interpolation`, `bracket1`…).

A la derecha, un **minimapa** muestra todo el archivo con el nombre de sus secciones (`// #region`, `// MARK:`, `#pragma mark`): un clic o un arrastre lleva allí. Paréntesis, corchetes, llaves y comillas se cierran solos (una selección queda envuelta, Intro entre dos llaves abre un bloque sangrado). El paréntesis del cursor se enmarca junto con el que le corresponde, y los demás lugares de la palabra bajo el cursor se iluminan. Guías de sangría, un cursor que se desliza, paneles que se deslizan. Cada uno se desactiva en las preferencias (*Más usados* reúne los ajustes que más se cambian).

### Los ajustes

Las *Preferencias* (`Ctrl+,`) tienen partes (apariencia, editor, archivos, explorador, confort, disposición, atajos) y una búsqueda, y cada ajuste muestra su clave. Todo está también en `settings.toml`, que solo guarda lo que difiere de los valores por defecto; un proyecto puede tener los suyos en `.vyron/settings.toml`.

- **Anidación de archivos** (`${capture}`, `${basename}`, `${extname}`, `${dirname}`): `Cargo.lock` bajo `Cargo.toml`, `main.js` bajo `main.ts`, los README y licencias bajo `README.md`. Las reglas se editan en las preferencias (`explorer.file_nesting.patterns`).

En cada envío, la CI comprueba el formato, ejecuta Clippy y las pruebas (incluidas pruebas que manejan la ventana: clics, teclas, escritura) y compila VYRON para **Linux (x86_64 y ARM), Windows y macOS (Apple silicon e Intel)**. Los programas se adjuntan a la ejecución, en *Actions → CI → Artifacts*; la versión Linux necesita glibc 2.39 o más reciente (Ubuntu 24.04, Debian 13, Fedora 40 y posteriores).

## Trabajar solo desde el móvil

Edita un archivo en github.com (o en la app de GitHub) y haz commit en cualquier rama.
Todo lo demás es automático:

1. **La CI** instala Rythme y Facile. Ejecuta `facile check site` y `facile test site`, y luego prueba la exportación estática.
2. Si todo pasa, la rama **se fusiona sola en `master`**. Una rama cuyo nombre empieza por `wip/` solo se prueba.
3. **GitHub Pages** se publica desde `master`.

### Una sola vez

- *Settings → Pages → Source*: **GitHub Actions**.

## En un ordenador (opcional)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # exportación estática en dist/
```

© 2026 Maxime Nathan Lestage. Todos los derechos reservados: ver [LICENSE](LICENSE).
