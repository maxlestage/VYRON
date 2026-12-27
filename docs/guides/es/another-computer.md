# Trabajar en otro ordenador

[English](../en/another-computer.md) · [Français](../fr/another-computer.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

*Archivo › Abrir una carpeta en otro ordenador (SSH)…* abre una carpeta de un servidor. La interfaz se queda en tu ordenador y allí no se instala nada.

**Es una prueba.** Puedes leer, editar, guardar, renombrar y eliminar. Git, los terminales, las tareas y los servidores de lenguaje aún no son posibles allí. Se ha probado con un servidor real en Linux; todavía no desde Windows ni macOS.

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

La primera vez, VYRON pregunta si puede ejecutar programas allí: son `find` y `grep`, que no cambian nada. Tu permiso vale solo para esta carpeta. Para retirarlo, haz clic en el ordenador en la barra de estado.

## La copia de aquí

Los archivos que abriste se guardan en este ordenador, en una carpeta que solo tu cuenta puede leer. Para borrarlos, abre la misma ventana y elige *Olvidar…* junto a la carpeta: allí no cambia nada.

Una copia que no se abre durante 30 días se borra sola, salvo si algo espera a ser enviado.
