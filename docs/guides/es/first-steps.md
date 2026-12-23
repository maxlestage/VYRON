# Primeros pasos

[English](../en/first-steps.md) · [Français](../fr/first-steps.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Abrir un proyecto

La pantalla de bienvenida abre una carpeta, un archivo o un archivo nuevo, y lista las carpetas recientes. También puedes soltar una carpeta o archivos en la ventana. *Archivo › Abrir reciente…* (`Ctrl+Mayús+Alt+O`) encuentra una carpeta o uno de los 20 últimos archivos.

Al volver a abrirlo, sigues donde lo dejaste: la carpeta, sus pestañas, cada cursor, el editor dividido y los terminales. *Continuar donde lo dejaste*, en las preferencias, lo desactiva.

Una carpeta nunca abierta en VYRON se abre en **modo restringido**: lees y editas sus archivos, pero nada de lo que contiene se ejecuta (ni Git, ni los servidores de lenguaje, ni sus tareas, sus pruebas, sus compilaciones o sus notebooks, ni el depurador, ni Neovim, ni un comando del agente), porque un repositorio con trampa puede lanzar un programa en cuanto se lee su estado.

Test Radar, Build Flow, Performance Observatory, Code Playground, la vista previa en vivo y los estudios también esperan, y lo dicen. El terminal sigue siendo tuyo: lo que escribes en él se ejecuta. El aviso del explorador lo explica; *Confiar en esta carpeta* lo inicia todo y lo recuerda, para ella y lo que contiene. Las carpetas que habías abierto antes de esta versión siguen aprobadas, pero un proyecto que usabas solo gracias a la confianza en una carpeta que agrupa varios la pide una vez para sí mismo.

Una carpeta que agrupa proyectos (`~/dev`, tu carpeta personal, un disco) no responde por ellos: aunque esté aprobada, cada proyecto que contiene pide tu confianza la primera vez que lo abres. Mientras una carpeta así está abierta, un archivo de un proyecto aún sin aprobar se lee y se edita, pero nada de ese proyecto se ejecuta. Un proyecto, en cambio, responde por todo lo que contiene, submódulos y paquetes incluidos: se reconoce por su repositorio o por el archivo que buscan sus herramientas (`Cargo.toml`, `package.json`, `Makefile`, `*.sln`…).

## Tres teclas para recordar

- `Ctrl+Mayús+P`: la paleta de comandos. Todos los comandos están ahí, los 8 últimos usados primero.
- `Ctrl+P`: ir a un archivo con unas letras de su nombre.
- `F1`: la guía dentro de VYRON, tema por tema, con un botón *Probar* en cada línea.

En macOS, `Cmd` sustituye a `Ctrl`.

## Archivos y pestañas

- El explorador (`Ctrl+Mayús+E`) crea, renombra, mueve (arrastrando), copia y borra archivos; un clic derecho lo muestra todo.
- Un clic abre un archivo en una pestaña de vista previa (su nombre en cursiva), que el siguiente sustituye; un doble clic o una edición la conserva.
- `Ctrl+Tab` vuelve a la pestaña usada justo antes; `Alt+1`…`Alt+9` muestran una pestaña por su lugar.
- `Ctrl+Mayús+T` reabre la última pestaña cerrada, en su lugar; *Reabrir una pestaña cerrada…* las lista.
- Un clic derecho en una pestaña la fija, o cierra las demás, las de la derecha, las guardadas.

## Guardar

`Ctrl+S` guarda; VYRON nunca deja medio archivo en el disco. *Archivo › Guardado automático* guarda un momento después del último cambio. Si VYRON se cierra con cambios sin guardar, vuelven al abrirlo de nuevo, todavía sin guardar.

## Después

- [Editar el código](edit.md) y [orientarte](find.md) en un proyecto.
- [Ajustes, temas y comodidad](settings.md).
