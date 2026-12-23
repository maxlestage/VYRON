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

## Un proyecto en línea, sin clonarlo

*Archivo › Abrir un proyecto en línea…* recibe la dirección de un proyecto de GitHub, GitLab, Gitea, Forgejo u otro servidor Git. Elige una rama: el proyecto se abre como una carpeta.

- **Lo que hay en tu ordenador**: una copia ligera, sin el historial, que VYRON guarda por ti. No tienes nada que clonar ni que mantener al día. Tu código se ejecuta aquí, no en el servidor.
- **Lo que no está publicado solo existe aquí.** Guardar escribe en este ordenador. El título de la ventana dice cuántos archivos no están publicados.
- **Publicar**: *Archivo › Publicar…*. Marca los archivos, lee las diferencias, di qué has cambiado, elige una rama nueva o la del proyecto. VYRON muestra lo que va a salir, y señala las contraseñas y los archivos privados. Después abre en tu navegador la página donde proponer la rama.
- **No se sobrescribe nada**: si alguien cambió la rama mientras tanto, VYRON se detiene y te ofrece una rama nueva.
- **Modo restringido**: mientras no confíes en el proyecto, nada de lo que contiene se ejecuta.

Para iniciar sesión, VYRON usa lo que Git ya usa, o un token de acceso. Un token va al llavero de tu ordenador, o solo se guarda hasta que se cierra VYRON; nunca en un archivo. Dale los menos permisos posibles:

| Servidor | Permisos del token |
| --- | --- |
| GitHub | *Fine-grained token*, solo este proyecto, *Contents* en lectura y escritura (*Workflows* también para cambiar los archivos de GitHub Actions) |
| GitLab | `write_repository` (`read_repository` para solo leer) |
| Gitea, Forgejo | `repository` en lectura y escritura |

Lo que VYRON aún no hace: traer los cambios de los demás a la copia (publica y vuelve a abrir el proyecto), mostrar el historial, descargar los archivos grandes de Git LFS y los submódulos. Se necesita Git 2.31 o posterior.

## Apartar, mirar atrás

- La casilla en la cabecera de los cambios los aparta (`git stash`); *Apartados* los vuelve a aplicar.
- *Git: historial del repositorio* dibuja los commits como un grafo. Desde un commit: crear una rama, revertirlo, aplicarlo aquí (cherry-pick) o *Rebase desde aquí…*.
- `Ctrl+Alt+T` muestra la historia de un archivo, commits de Git y guardados locales, para comparar o recuperar una versión antigua.
- *Git: copiar el enlace de las líneas* da un enlace de GitHub (GitLab, Bitbucket…) a las líneas seleccionadas.

## Los conflictos

Tras una fusión o un rebase, cada conflicto se colorea, y una barra conserva un lado, el otro, los dos, o se lo pide a la IA. Un aviso dice qué está haciendo git: *Continuar*, *Saltar este commit* o *Abandonar*.

## Varias ramas a la vez

`Ctrl+Alt+W` (*Parallel Workspaces*) mantiene varias ramas abiertas lado a lado, cada una en su carpeta con sus pestañas.
