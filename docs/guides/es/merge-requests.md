# Solicitudes de fusión

[English](../en/merge-requests.md) · [Français](../fr/merge-requests.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Una solicitud de fusión (*pull request* en GitHub) propone una rama al proyecto, y se habla de ella antes de que entre. *Herramientas › Solicitudes de fusión* lo hace en VYRON, para un proyecto en GitHub, GitLab, Gitea o Forgejo, en los sitios públicos o en un servidor tuyo.

## Leer una

La lista muestra las que esperan, primero la última que se movió. Abre una: su discusión, y luego sus archivos. Un archivo muestra cada línea quitada y añadida, con lo que se dijo en esa línea. Un comentario sobre una línea que cambió después está al final de su archivo, con la marca *sobre una versión anterior*.

Un proyecto público se lee sin cuenta. Uno privado, y cualquier respuesta, piden [tu cuenta](git.md) del sitio.

## Responder

- **Una línea**: haz clic en ella, y escribe. Tu texto sale enseguida hacia el sitio, con tu nombre.
- **Una discusión**: *Responder*, debajo.
- **El conjunto**: *Dar tu opinión*, y luego *Aprobar*, *Pedir cambios* o *Solo comentar*. GitLab no permite pedir cambios desde fuera: solo están las otras dos. En tu propia solicitud, solo puedes comentar.

Lo que dices vale para el commit que leíste. Si alguien añadió otros después, el sitio lo rechaza, no se hace nada en tu nombre, y tu texto se queda en la ventana.

## Fusionar

*Fusionar…* pregunta antes, y nombra la rama de destino. *En un solo commit* reúne los commits en uno. Las reglas del proyecto siguen siendo las del sitio: VYRON no evita una aprobación o una comprobación que falta.

## Proponer la tuya

1. Trabaja en [una rama](git.md) tuya, haz commit, y publícala.
2. En la lista, *Proponer* muestra el nombre de tu rama. Pon un título, di lo que cambia y por qué.
3. Marca *Borrador* mientras no esté terminada.

## Lo que puede tu token

El que VYRON te hace crear para tus proyectos los lista y publica. Las solicitudes piden un permiso más, solo si las usas; añádelo en la página de tu token:

| Sitio | Para leer | Para responder, proponer y fusionar |
|---|---|---|
| GitHub | Pull requests: Read-only | Pull requests, y Contents para fusionar: Read and write |
| GitLab | `read_api` | `api` |
| Gitea, Forgejo | `read:repository`, `read:issue` | `write:repository`, `write:issue` |

## Aún no está

Bitbucket y Azure DevOps, elegir quién revisa, y resolver una discusión: su página en el sitio lo hace.
