# Trabajar en el contenedor del proyecto

[English](../en/dev-container.md) · [Français](../fr/dev-container.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Muchos proyectos describen su entorno en un archivo `.devcontainer/devcontainer.json`: qué herramientas y en qué versiones. VYRON arranca ese entorno con Docker. No hay nada más que instalar, y tus archivos se quedan en tu ordenador.

**Es un comienzo.** Los terminales, las tareas, las pruebas, Build Center, los flujos, los comandos del agente de VYRON, los servidores de lenguaje y el depurador se ejecutan en él. El de Go, JavaScript y TypeScript, Performance Observatory, Build Flow, los agentes externos y un agente que trabaja en una copia del proyecto siguen usando las herramientas de tu ordenador. Se ha probado con un Docker real en Linux; todavía no en Windows ni en macOS.

## Arrancarlo

1. Hace falta Docker, en marcha.
2. Abre el proyecto. Si describe un contenedor, *Contenedor* aparece en la barra de estado: haz clic, o pasa por *Herramientas › Contenedor de desarrollo*.
3. Lee lo que pide y pulsa *Arrancar*. La primera vez, la imagen se descarga o se construye: puede tardar varios minutos, y puedes seguir trabajando.

Nada arranca sin ese clic, ni en una carpeta que no hayas aprobado.

## Leer lo que pide

La ventana muestra primero lo que toca tu ordenador:

- un comando ejecutado en tu ordenador, fuera del contenedor;
- una carpeta tuya que el contenedor podría leer y cambiar;
- una de tus variables, de la que solo se muestra el nombre;
- un puerto abierto, y un derecho que los contenedores no suelen tener.

Un triángulo marca lo que merece una lectura atenta. Si la imagen pide más que la descripción, no lo recibe, y la ventana lo dice.

Las herramientas que añade la descripción (*features*) también aparecen con su nombre. VYRON las descarga cuando arrancas, desde la dirección escrita, y las instala en la imagen. Si una pide a tu ordenador más de lo que dice la descripción, no se hace nada: la lista crece y hay que hacer clic otra vez. Un proyecto que guarda un `devcontainer-lock.json` recibe exactamente las versiones escritas en él.

## Trabajar en él

- *Nuevo terminal* y las tareas se abren en el contenedor. Su nombre está en la pestaña, y en verde en la barra de estado.
- Para un terminal de tu ordenador, elige su shell en el menú junto a *+*.
- Un archivo nombrado por un programa del contenedor se abre con un clic, en su sitio aquí.
- Lo que creas en el contenedor también es tuyo aquí.
- Test Radar, Build Center y los flujos también lo siguen, una vez unido el contenedor. Sus errores siguen llevando a tus archivos.
- Si hay un servidor de lenguaje instalado en el contenedor, es el que completa y subraya: conoce las bibliotecas de allí. *Ir a la definición* abre su código, en solo lectura. Si no, VYRON conserva el de tu ordenador, y la barra de estado lo dice.
- El depurador (F5) ejecuta tu programa en el contenedor y se detiene en tus archivos. Si no está instalado allí, la consola da el comando: añádelo a la imagen para no repetirlo. Con Go, JavaScript y TypeScript, sigue en tu ordenador, y la consola lo dice.
- Un paso hecho en tu ordenador se rehace en el contenedor: sus herramientas son otras.
- Un paso que pide protección (`writes` o `internet`) no se lanza allí: VYRON no la pone dentro de un contenedor, y lo dice.
- Un entorno de Python (`.venv`) creado en tu ordenador no funciona en el contenedor: créalo de nuevo allí.

## Detener, rehacer, eliminar

- *Detener* conserva lo que se instaló en el contenedor. Al cerrar VYRON también se detiene, salvo que el proyecto pida lo contrario.
- *Rehacer* sigue una descripción que cambió. Lo que habías instalado a mano se pierde.
- *Eliminar* quita el contenedor y la imagen hecha para él. Ninguno de los tres toca los archivos del proyecto.

## Lo que todavía no se sigue

- Los proyectos hechos de varios contenedores con Compose: VYRON lo dice y no arranca nada.
- Una herramienta añadida que está en un registro privado: VYRON no inicia sesión en ninguno.
- Podman, y un proyecto que está en otro ordenador.
