# Trabajar en el contenedor del proyecto

[English](../en/dev-container.md) · [Français](../fr/dev-container.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Muchos proyectos describen su entorno en un archivo `.devcontainer/devcontainer.json`: qué herramientas y en qué versiones. VYRON arranca ese entorno con Docker o Podman. No hay nada más que instalar, y tus archivos se quedan en tu ordenador.

**Es un comienzo.** Los terminales, las tareas, las pruebas, Build Center, los flujos, los comandos del agente de VYRON, los servidores de lenguaje y el depurador se ejecutan en él, y lo que mides se mide ahí. Los agentes externos siguen usando las herramientas de tu ordenador. Se ha probado con un Docker real en Linux; todavía no en Windows ni en macOS.

## Arrancarlo

1. Hace falta Docker, en marcha, o Podman. Si están los dos, VYRON usa Docker.
2. Abre el proyecto. Si describe un contenedor, *Contenedor* aparece en la barra de estado: haz clic, o pasa por *Herramientas › Contenedor de desarrollo*.
3. Lee lo que pide y pulsa *Arrancar*. La primera vez, la imagen se descarga o se construye: puede tardar varios minutos, y puedes seguir trabajando.

Nada arranca sin ese clic, ni en una carpeta que no hayas aprobado.

## Leer lo que pide

La ventana muestra primero lo que toca tu ordenador:

- un comando ejecutado en tu ordenador, fuera del contenedor;
- una carpeta tuya que el contenedor podría leer, y cambiar si nada lo impide;
- una de tus variables, de la que solo se muestra el nombre;
- un puerto abierto, y un derecho que los contenedores no suelen tener.

Un triángulo marca lo que merece una lectura atenta. Si la imagen pide más que la descripción, no lo recibe, y la ventana lo dice.

Las herramientas que añade la descripción (*features*) también aparecen con su nombre. VYRON las descarga cuando arrancas, desde la dirección escrita, y las instala en la imagen. Si una pide a tu ordenador más de lo que dice la descripción, no se hace nada: la lista crece y hay que hacer clic otra vez. Un proyecto que guarda un `devcontainer-lock.json` recibe exactamente las versiones escritas en él.

## Con varios contenedores

Algunos proyectos describen varios contenedores con Compose: el sitio en uno, su base de datos en otro. Trabajas en el que nombra la descripción; los demás arrancan, se detienen y desaparecen con él.

La ventana los nombra y muestra lo que cada uno pide a tu ordenador, una vez leídos todos los archivos Compose. Si eso cambia entre tu lectura y tu clic, no arranca nada: la lista se actualiza y hay que hacer clic otra vez. Hace falta «docker compose», que viene con Docker Desktop.

## Con Podman

No hay nada que ajustar: lo que escribes en el contenedor también es tuyo aquí, incluso sin permisos de administrador. Tres diferencias:

- Un `Dockerfile` que parte de un nombre corto (`FROM node:24`) puede ser rechazado: Podman no siempre sabe dónde buscar. Escribe `docker.io/library/node:24`.
- Para varios contenedores también hace falta «docker compose» (no `podman-compose`) y el servicio de Podman: `systemctl --user enable --now podman.socket`.
- En Fedora y similares, la protección SELinux se retira para este contenedor; si no, no leería el proyecto.

## Trabajar en él

- *Nuevo terminal* y las tareas se abren en el contenedor. Su nombre está en la pestaña, y en verde en la barra de estado.
- Para un terminal de tu ordenador, elige su shell en el menú junto a *+*.
- Un archivo nombrado por un programa del contenedor se abre con un clic, en su sitio aquí.
- Lo que creas en el contenedor también es tuyo aquí.
- Test Radar, Build Center y los flujos también lo siguen, una vez unido el contenedor. Sus errores siguen llevando a tus archivos.
- Performance Observatory y Build Flow miden lo que pasa en el contenedor; la palabra *Contenedor* lo dice. Esas cifras nunca se comparan con las de tu ordenador. Solo la pestaña *Por función* sigue midiendo aquí.
- Si hay un servidor de lenguaje instalado en el contenedor, es el que completa y subraya: conoce las bibliotecas de allí. *Ir a la definición* abre su código, en solo lectura. Si no, VYRON conserva el de tu ordenador, y la barra de estado lo dice.
- El depurador (F5) ejecuta tu programa en el contenedor y se detiene en tus archivos. Si no está instalado allí, la consola da el comando: añádelo a la imagen para no repetirlo. *Conectarse a un programa en marcha* muestra también los programas del contenedor, marcados *Contenedor*; al detener, el programa continúa. Si el sistema lo rechaza, añade `"capAdd": ["SYS_PTRACE"]` a la descripción y rehaz el contenedor: VYRON nunca da ese derecho por sí solo.
- Cuando el agente de VYRON trabaja en una copia del proyecto, se hace para ella un contenedor igual, con lo que habías instalado, y se elimina al final. De tus archivos solo ve esa copia; los volúmenes del proyecto no están. Pero tiene la misma red: un comando que aceptas puede cambiar la base de datos de otro contenedor.
- Un paso hecho en tu ordenador se rehace en el contenedor: sus herramientas son otras.
- Un paso que pide protección (`writes` o `internet`) no se lanza allí: VYRON no la pone dentro de un contenedor, y lo dice.
- Los comandos que prepara VYRON son los del contenedor: el Python de su `.venv`, sus programas, su shell. Un `.venv` creado en tu ordenador no funciona allí: VYRON lo deja de lado, créalo de nuevo allí.

## Detener, rehacer, eliminar

- *Detener* conserva lo que se instaló en el contenedor. Al cerrar VYRON también se detiene, salvo que el proyecto pida lo contrario.
- *Rehacer* sigue una descripción que cambió. Lo que habías instalado a mano se pierde.
- *Eliminar* quita el contenedor y la imagen hecha para él. Los volúmenes con nombre se quedan, con los datos de una base por ejemplo. Ninguno de los tres toca los archivos del proyecto.

## Lo que todavía no se sigue

- Una herramienta añadida que está en un registro privado: VYRON no inicia sesión en ninguno.
- Un proyecto que está en otro ordenador.
