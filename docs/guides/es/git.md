# Trabajar con Git

[English](../en/git.md) · [Français](../fr/git.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

VYRON usa el `git` de tu ordenador, con tus credenciales. A una carpeta sin repositorio se le propone crear uno.

## Ver los cambios

- En el margen, verde para las líneas añadidas, azul para las cambiadas, una marca roja para las quitadas. Un clic muestra las líneas antiguas, las devuelve, o **prepara solo este cambio**.
- Al final de la línea del cursor: quién la cambió por última vez, cuándo y por qué.
- En el explorador, una letra para cada archivo cambiado (M, A, U, D).

## Confirmar

`Ctrl+Mayús+G` abre la vista Git: `+` prepara, `−` saca del índice. Escribe el mensaje, `Ctrl+Intro` confirma. El botón ✦ junto a *Confirmar* escribe el mensaje con la IA, al estilo de tus últimos commits.

## Entender un cambio

Encima de los cambios, despliega *Entender este cambio* (o *Entender › Git: entender este cambio*). Antes de confirmar, VYRON te dice ahí:

- en qué quedaría la nota de *Salud del proyecto*, y qué la mueve;
- los secretos que ibas a confirmar, con su línea;
- los archivos que hay que mirar de cerca: los que cambian a menudo, los que ya nadie presente conoce, los que conoce sobre todo otra persona, y a quién pedir una revisión;
- los tests encontrados para cada archivo de código.

Si has preparado cambios, solo se leen esos. *Desde main* dice lo mismo de todos los commits de tu rama.

Los tests se encuentran leyendo el código: los que importan el archivo o llevan su nombre. VYRON no mide qué líneas ejecutan. La primera lectura recorre todo el historial y tarda unos segundos en un repositorio grande; no se envía nada.

## Ramas y sincronización

Un clic en la rama de la barra de estado lista las ramas; escribe un nombre nuevo para crear una. Traer, integrar y enviar están en la cabecera de la vista Git.

## Apartar, mirar atrás

- La casilla en la cabecera de los cambios los aparta (`git stash`); *Apartados* los vuelve a aplicar.
- *Git: historial del repositorio* dibuja los commits como un grafo. Desde un commit: crear una rama, revertirlo, aplicarlo aquí (cherry-pick) o *Rebase desde aquí…*.
- `Ctrl+Alt+T` muestra la historia de un archivo, commits de Git y guardados locales, para comparar o recuperar una versión antigua.
- *Git: copiar el enlace de las líneas* da un enlace de GitHub (GitLab, Bitbucket…) a las líneas seleccionadas.

## Los conflictos

Tras una fusión o un rebase, cada conflicto se colorea, y una barra conserva un lado, el otro, los dos, o se lo pide a la IA. Un aviso dice qué está haciendo git: *Continuar*, *Saltar este commit* o *Abandonar*.

## Varias ramas a la vez

`Ctrl+Alt+W` (*Parallel Workspaces*) mantiene varias ramas abiertas lado a lado, cada una en su carpeta con sus pestañas.
