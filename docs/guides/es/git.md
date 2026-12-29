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
- los tests encontrados para cada archivo de código;
- los archivos que cambian casi siempre con estos y que faltan aquí: una costumbre leída en tus últimos 100 commits, tú decides.

Si has preparado cambios, solo se leen esos. *Desde main* dice lo mismo de todos los commits de tu rama.

Los tests se encuentran leyendo el código: los que importan el archivo o llevan su nombre. Una vez medidas las líneas en Test Radar, se señalan las que añades sin test. La primera lectura recorre todo el historial y tarda unos segundos en un repositorio grande; no se envía nada.

## Ramas y sincronización

Un clic en la rama de la barra de estado lista las ramas; escribe un nombre nuevo para crear una. Traer, integrar y enviar están en la cabecera de la vista Git.

- **Fusionar**: *Git: fusionar una rama aquí…* y elígela: sus commits llegan a la rama en la que estás. Guarda antes tus archivos. Si las dos cambiaron las mismas líneas, la vista Git muestra los archivos por resolver, o abandona la fusión. Para hablarlo antes con los demás: [las solicitudes de fusión](merge-requests.md).
- **Eliminar**: *Git: eliminar una rama…*. VYRON dice primero si hay commits que no están en ninguna otra parte, y cuáles. Solo se elimina la rama de este ordenador; la del sitio se queda. El mensaje da su último commit: `git branch nombre commit` la devuelve.
- **Clonar**: *Archivo › Clonar un proyecto de Git…*, su dirección o tu lista, una rama y la carpeta donde ponerlo. Tienes todo el historial y todas las ramas, en una carpeta tuya. Un token dado a VYRON no se escribe allí: para integrar y enviar, Git se conecta a su manera.

## Preparar una versión

*Herramientas › Changelog Writer* (`Ctrl+Alt+Y`) ordena los commits desde la última etiqueta y propone el número siguiente. *Preparar la versión…* hace el resto, en un proyecto entero de este ordenador:

- **Los archivos**: VYRON muestra los que dicen la versión (`Cargo.toml`, `package.json`, `pyproject.toml`…) y los que cambian con ellos, como `Cargo.lock`. Marca los que toman el nuevo número; un archivo de otro número se queda como está.
- **Confirmar y etiquetar**: el número, las notas en `CHANGELOG.md`, un commit de esos archivos solamente y luego la etiqueta. Tus otros cambios quedan aparte. *Solo cambiar los archivos* se detiene antes de Git.
- **Enviar**: nada sale sin tu sí. VYRON dice la rama, la etiqueta y adónde van; las dos salen juntas, o ninguna.
- **La página de la versión**: una vez enviada la etiqueta, *Página de la versión en…* mira lo que hay en GitHub, GitLab, Gitea o Forgejo. Si aún no hay página, VYRON muestra el título, las notas leídas en `CHANGELOG.md`, el proyecto y tu cuenta, y la crea después de tu sí. *Publicar v1.2.0…*, junto a la etiqueta elegida, también lleva ahí para una versión ya hecha. Si la etiqueta no está en el servidor, VYRON propone enviarla antes: sin ella, el sitio pondría otra, en el lugar equivocado.
- **Los archivos de la versión**: *Adjuntar un archivo…*, en el mismo lugar, añade lo que la gente descarga (un paquete, un programa). Un archivo de claves o contraseñas se rechaza. Los archivos salen antes que la página: se muestra con todos, o no se muestra. En GitLab se guardan entre los paquetes del proyecto y la página lleva a ellos. Un espacio o un acento en un nombre se convierte en un punto, como en GitHub.
- **De dónde vienen estos archivos**: para los que un paso de un flujo [hizo y guardó](../../platform/artifacts.md), VYRON escribe debajo el paso y el commit, y avisa si no es el de la etiqueta. Una casilla añade `provenance.jsonl`, que lo dice a quien descarga, con los comandos y las herramientas. [Qué contiene](../../platform/provenance.md).
- **Comprobar una descarga**: con los archivos sale `SHA256SUMS`, la lista de sus huellas, salvo si desmarcas la casilla. Si Git ya firma tus commits (`user.signingkey`), otra casilla firma esta lista con la misma clave, SSH u OpenPGP; VYRON no ve ni la clave ni su contraseña. Con todo descargado en una misma carpeta: `sha256sum -c SHA256SUMS`, luego `gpg --verify SHA256SUMS.asc SHA256SUMS`, o para SSH `ssh-keygen -Y verify -f firmantes -I nora@example.com -n file -s SHA256SUMS.sig < SHA256SUMS`, donde `firmantes` contiene la dirección y la clave pública.
- **Publicar los paquetes**: *Paquetes*, junto a la página de la versión, muestra los del proyecto para crates.io, npm y PyPI. *Ver lo que saldría* los prepara sin enviar nada, y muestra cada archivo; un archivo de claves lo detiene todo. Tras tu sí, los envía el terminal, con tu cuenta: VYRON no ve ni token ni contraseña. Hay que estar en la etiqueta, sin cambios pendientes. [Qué se comprueba](../../platform/packages.md).

VYRON se detiene si la etiqueta ya existe, o si uno de esos archivos tiene cambios que aún no has confirmado.

## Un proyecto en línea, sin clonarlo

*Archivo › Abrir un proyecto en línea…* abre un proyecto de dos maneras:

- **En la lista de los tuyos**: *Elegir entre mis proyectos…*, en GitHub, GitLab, Gitea, Forgejo, Bitbucket o Azure DevOps, incluidos los servidores de empresa. Conectas tu cuenta una vez: VYRON abre la página del sitio donde crear un token, dice qué permisos elegir, y pegas el token. Tus proyectos aparecen; escribe para buscar, `↑` `↓` e `Intro` para elegir.
- **Por su dirección**, en cualquier servidor Git.

Elige una rama: el proyecto se abre como una carpeta. Si es muy grande, puedes [descargar solo algunas carpetas](#descargar-solo-algunas-carpetas).

- **Lo que hay en tu ordenador**: una copia ligera, sin el historial, que VYRON guarda por ti. No tienes nada que clonar. No se actualiza sola: lo pides cuando quieras. Tu código se ejecuta aquí, no en el servidor.
- **Lo que no está publicado solo existe aquí.** Guardar escribe en este ordenador. El título de la ventana dice cuántos archivos no están publicados.
- **Publicar**: *Archivo › Publicar…*. Marca los archivos, lee las diferencias, di qué has cambiado, elige una rama nueva o la del proyecto. VYRON muestra lo que va a salir, y señala las contraseñas y los archivos privados. Después abre en tu navegador la página donde proponer la rama.
- **No se sobrescribe nada**: si alguien cambió la rama mientras tanto, VYRON se detiene y te deja elegir: traer esos cambios, o publicar en una rama nueva.
- **Traer lo que cambió en línea**: el botón está en la vista de Git (o *Git: integrar (pull)*). Primero se guarda aparte una copia de tu trabajo y luego se une con el de los demás. Si no encajan, VYRON muestra los archivos por resolver: te quedas con tu versión, con la versión en línea, o abres el archivo. *Dejar mi trabajo como antes* lo deshace todo, mientras no hayas publicado ni descargado más archivos del proyecto desde entonces. Si la rama se ha reescrito en línea, VYRON te lo pregunta antes de cambiar nada.
- **Modo restringido**: mientras no confíes en el proyecto, nada de lo que contiene se ejecuta.
- **Ordenar tus proyectos**: *Archivo › Mis proyectos en línea…* muestra los que están en este ordenador, el espacio que ocupan y cuáles tienen trabajo sin publicar. Los abres, los actualizas o los quitas de aquí.
  - *Actualizar* trae la última versión. Si VYRON necesita que decidas, no cambia nada y propone *Abrir y actualizar*.
  - *Quitar…* no cambia nada en línea. VYRON se niega si el proyecto tiene trabajo sin publicar, incluido un documento sin guardar. No ve el texto sin guardar en otros programas: ciérralos antes. Si tiene archivos que Git ignora, o tags y notas creados aquí, VYRON te enseña la lista y luego mueve el proyecto a la Papelera: el espacio se libera cuando la vacías. Para recuperarlo, restáuralo y reinicia VYRON.
- **Tener el historial**: en la misma ventana, *Traer todo el historial* descarga todos los commits anteriores de la rama. Hotspots, Knowledge Map, Secret History, el historial del repositorio y el autor de cada línea funcionan entonces en este proyecto, una vez que confías en él; algunos necesitan además [todos sus archivos](#descargar-solo-algunas-carpetas). En un proyecto antiguo puede tardar; puedes pararlo.

Para abrir un proyecto por su dirección, VYRON usa lo que Git ya usa, o un token de acceso; para la lista de tus proyectos hace falta un token. Es el mismo para todo un sitio (en Azure DevOps, para una organización): sirve para listar, abrir y publicar. Un token va al llavero de tu ordenador, o solo se guarda hasta que se cierra VYRON; nunca en un archivo. Dale estos permisos, y ninguno más:

| Servidor | Permisos del token |
| --- | --- |
| GitHub | *Fine-grained token*, los proyectos que VYRON puede ver, *Contents* en lectura y escritura; *Metadata* en lectura viene con él (*Workflows* también para cambiar los archivos de GitHub Actions; *Actions* en lectura para seguir la CI de un proyecto privado, en escritura para volver a lanzarla) |
| GitLab | `read_api` y `write_repository` (`read_api` y `read_repository` para solo leer); `write_repository` solo abre un proyecto por su dirección, pero no permite ver la lista; `api` para volver a lanzar la CI o crear la página de una versión |
| Gitea, Forgejo | `read:user` y `write:repository` (`read:user` y `read:repository` para solo leer) |
| Bitbucket (bitbucket.org) | un token de API *with scopes*, para la aplicación Bitbucket: `read:user:bitbucket`, `read:workspace:bitbucket`, `read:repository:bitbucket` y `write:repository:bitbucket` (sin el último para solo leer). Una contraseña de aplicación no sirve |
| Bitbucket Data Center | *HTTP access token* de tu cuenta: *Project read* y *Repository write* (*Project read* y *Repository read* para solo leer) |
| Azure DevOps | *Personal access token*, para una sola organización: *Code: Read & write* (*Code: Read* para solo leer) |
| Azure DevOps Server | el mismo permiso, con un token creado en ese servidor |

- **Bitbucket**: en bitbucket.org, la lista solo tiene los proyectos de tus espacios de trabajo. Si te invitaron a un proyecto de otro espacio, ábrelo por su dirección.
- **Azure DevOps**: un token solo sirve para una organización. Da la dirección con su nombre, por ejemplo `https://dev.azure.com/mi-organizacion`; para otra organización hace falta otro token. En el servidor de una empresa, da la dirección de la colección, por ejemplo `https://servidor.ejemplo.es/tfs/DefaultCollection`. Si tu organización prohíbe los tokens, abre el proyecto por su dirección, con *Mi conexión habitual de Git*.

**Lo que aún no se ha probado**: se han abierto proyectos públicos reales de GitHub, GitLab y Gitea. Lo demás solo se ha probado en servidores de imitación: conectar una cuenta, descargar solo algunas carpetas, publicar, traer lo que otros han cambiado, traer todo el historial y descargar un archivo grande de Git LFS, en todos estos sitios; e incluso abrir un proyecto, en Forgejo, Bitbucket, Azure DevOps y los servidores de empresa.

*Cuentas…*, en la ventana *Abrir un proyecto en línea*, muestra los sitios conectados y los olvida: VYRON borra entonces el token de este ordenador. Sigue existiendo en el sitio; un enlace lleva a la página donde borrarlo. En el llavero del sistema, un token está a nombre de `VYRON`, con `git:` seguido de la dirección del sitio, por ejemplo `git:https://git.ejemplo.es` (en Azure DevOps, con la organización: `git:https://dev.azure.com/mi-organizacion`).

**Los archivos grandes de Git LFS** no vienen con el proyecto: al abrir uno, una página ocupa su lugar, con su tamaño y *Descargar*. Ves por dónde va la descarga, y *Detener* la detiene al momento. Cuando llega, el archivo se abre como los demás. Cuando otros cambian un archivo grande que tienes, VYRON te dice después de la actualización que hay una versión nueva para descargar.

- Un archivo grande que has cambiado aún no se puede publicar: VYRON lo muestra en la ventana de publicación y no lo envía.
- VYRON no descarga un archivo grande que un programa debe transformar, ni los que un proyecto guarda en un servidor distinto del suyo.

Lo que VYRON aún no hace: traer las versiones (tags), que Changelog Writer necesita, publicar un archivo grande de Git LFS cambiado, y descargar los submódulos. Se necesita Git 2.31 o posterior.

Las diez últimas copias de tu trabajo guardadas aparte quedan en el proyecto, con los nombres `refs/vyron/aside/` de Git.

### Descargar solo algunas carpetas

Para un proyecto muy grande: lo ves todo y solo descargas lo que necesitas. Si no es tan grande, ábrelo entero: no faltará nada.

- **Elegir**: una vez elegida la rama, haz clic en *Elegir carpetas…*. El proyecto se abre únicamente con los archivos de su raíz. Marca las carpetas que quieras y luego *Descargar*. VYRON dice cuántos archivos tienen; su tamaño no se sabe de antemano.
- **Elegir otras más tarde**: *Archivo › Carpetas del proyecto en línea…*, o *Elegir carpetas…* en la vista de Git. *Descargar todo* trae el resto.
- **Los nombres en gris con una nube** están solo en línea. Abre uno de esos archivos: una página ofrece *Descargar* o *Descargar su carpeta*. VYRON nunca lo muestra vacío y se niega a crear un archivo en su lugar.
- **La búsqueda y las herramientas** solo leen lo que hay en tu ordenador, y dicen cuántos archivos les faltan. Los agentes también están avisados: no deben volver a crear esos archivos.
- **Lo que necesita todos los archivos**: Knowledge Map, Code Timeline, Repo Weight, Secret History, el autor de cada línea y las diferencias de un commit antiguo. Usa antes *Descargar todo*. Knowledge Map, Secret History y el autor de cada línea necesitan además *Traer todo el historial*; Hotspots solo necesita el historial.
- **Publicar**: no se pierde nada, lo que no has descargado sigue en línea tal como está. Si un programa escribió en el lugar de un archivo que nunca has visto, VYRON no lo publica sin ti: *Descargar la versión en línea y comparar* muestra las diferencias y conserva tu versión.
- **Si el servidor no sabe enviar un proyecto por partes**, VYRON lo dice: abre entonces el proyecto entero, con el botón de al lado.
- **Si abrir el proyecto entero tarda mucho**, VYRON propone *Parar y elegir carpetas* cuando el servidor lo permite. Lo que ya se había recibido se pierde.
- **Los límites**: lo que está solo en línea no se puede renombrar, mover ni borrar antes de descargarlo. Un programa ejecutado aquí no ve esos archivos: una compilación puede fallar. VYRON no sabe quitar una sola carpeta ya descargada: para liberar el espacio, publica tu trabajo, quita el proyecto (*Archivo › Mis proyectos en línea…*) y vuelve a abrirlo con *Elegir carpetas…*. Los archivos grandes de Git LFS no vienen con *Descargar todo*: abre el que necesites y pulsa *Descargar*.

## Apartar, mirar atrás

- La casilla en la cabecera de los cambios los aparta (`git stash`); *Apartados* los vuelve a aplicar.
- *Git: historial del repositorio* dibuja los commits como un grafo. Desde un commit: crear una rama, revertirlo, aplicarlo aquí (cherry-pick) o *Rebase desde aquí…*.
- `Ctrl+Alt+T` muestra la historia de un archivo, commits de Git y guardados locales, para comparar o recuperar una versión antigua.
- *Git: copiar el enlace de las líneas* da un enlace de GitHub (GitLab, Bitbucket, Azure DevOps…) a las líneas seleccionadas.

## Los conflictos

Tras una fusión o un rebase, cada conflicto se colorea, y una barra conserva un lado, el otro, los dos, o se lo pide a la IA. Un aviso dice qué está haciendo git: *Continuar*, *Saltar este commit* o *Abandonar*.

## Varias ramas a la vez

`Ctrl+Alt+W` (*Parallel Workspaces*) mantiene varias ramas abiertas lado a lado, cada una en su carpeta con sus pestañas.
