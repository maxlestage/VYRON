# Trabajar en otro ordenador

[English](../en/another-computer.md) · [Français](../fr/another-computer.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

*Archivo › Abrir una carpeta en otro ordenador (SSH)…* abre una carpeta de un servidor. La interfaz se queda en tu ordenador y allí no se instala nada.

**Es una prueba.** Puedes leer, editar, guardar, renombrar y eliminar. Con tu permiso, las búsquedas, los terminales y Git trabajan allí. Las tareas y los servidores de lenguaje aún no son posibles allí. Se ha probado con un servidor real en Linux; todavía no desde Windows ni macOS.

## Abrir

1. Escribe la dirección, como `nora@example.com:/srv/shop`, o elige un ordenador de tus ajustes de SSH.
2. La primera vez, VYRON muestra la huella del ordenador. Compárala con la que te dé la persona que lo administra.
3. Si se pide una contraseña, se queda en memoria hasta que cierres VYRON. Nunca se escribe.

VYRON usa el programa `ssh` de tu sistema, con tus claves y tus ajustes.

## Editar

- Un archivo llega cuando lo abres. Los nombres en gris están solo en el otro ordenador.
- Lo que guardas se escribe primero aquí y luego se envía. La barra de estado dice cuándo ha llegado.
- Si la conexión se corta, sigue: todo sale cuando vuelve, aunque hayas cerrado VYRON mientras tanto.
- Si alguien cambió el archivo allí, no se sobrescribe nada: compara, quédate con tu versión o toma la otra.

## Renombrar y eliminar

- Renombrar, mover y eliminar se hace primero allí: hay que estar conectado.
- El otro ordenador no tiene papelera, así que *Eliminar…* te pregunta antes. Lo que ya había llegado aquí va a la papelera de este ordenador.
- Un archivo que cambió allí desde que llegó aquí no se renombra ni se elimina: ábrelo primero.
- Lo que se añade, cambia o elimina allí aparece solo a los pocos segundos.

## Buscar

*Buscar en el proyecto* busca en los archivos que ya están aquí. *Buscar también en…*, o Intro, busca en todos los demás y trae los que contienen el texto.

La primera vez, VYRON pregunta si puede ejecutar programas allí: son `find` y `grep`, que no cambian nada. Tu permiso vale solo para esta carpeta, terminales y Git incluidos. Para retirarlo, haz clic en el ordenador en la barra de estado.

## Abrir un terminal

*Nuevo terminal* se abre en el otro ordenador, en la carpeta del proyecto, con el shell de tu cuenta. *Abrir un terminal aquí*, en el explorador, parte de la carpeta elegida. Lo que escribes en él se ejecuta allí.

- Una contraseña que ya diste no se vuelve a pedir. Si hace falta otra, la pregunta llega en una ventana, nunca en el terminal.
- Si la conexión se corta, el terminal lo dice y lo que se ejecutaba en él se detiene. Intro abre otro.
- Para un terminal de este ordenador, elige su shell en el menú junto a *+*. Se abre en tu carpeta personal.

## Usar Git

La vista Git, las diferencias y el historial muestran el repositorio del otro ordenador. Preparar, confirmar, cambiar de rama, apartar cambios, recibir y enviar también se hace allí, con el Git instalado allí y los ajustes de tu cuenta.

- Guarda y luego confirma: VYRON espera a que tus archivos hayan llegado antes de ejecutar Git.
- Después de cambiar de rama, los archivos abiertos se actualizan solos. Un texto que no guardaste se conserva.
- Si Git necesita una contraseña para enviar, hazlo en un terminal del otro ordenador.
- El repositorio debe empezar en la carpeta abierta. Reorganizar los commits todavía se hace en un terminal.

## La copia de aquí

Los archivos que abriste se guardan en este ordenador, en una carpeta que solo tu cuenta puede leer. Para borrarlos, abre la misma ventana y elige *Olvidar…* junto a la carpeta: allí no cambia nada.

Una copia que no se abre durante 30 días se borra sola, salvo si algo espera a ser enviado.
