# Desplegar, y volver atrás

[English](../en/deploy.md) · [Français](../fr/deploy.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Un flujo puede poner tu proyecto en línea, o copiarlo donde se usa. VYRON te muestra lo que va a salir, espera tu acuerdo y recuerda qué versión está puesta. No impone ningún servicio: son tus propios comandos.

## Decir adónde va

En `vyron.workflow.toml`, en la raíz del proyecto:

```toml
format = 1

[[workflow]]
id = "online"
name = "Poner en línea"
target = "production"
address = "https://tienda.example.com"
back = "undo"

[[workflow.step]]
id = "tests"
run = "npm test"

[[workflow.step]]
id = "send"
run = "sh scripts/deploy.sh"

[[workflow]]
id = "undo"
name = "Volver atrás"

[[workflow.step]]
id = "put-back"
run = "sh scripts/put-back.sh"
```

- `target` nombra el destino. Puedes tener varios, «pruebas» y «production» por ejemplo, cada uno con su flujo.
- `address` es la página que abrir para ver el resultado. Es opcional.
- `back` nombra el flujo que vuelve a poner una versión anterior. También es opcional: algunos destinos no lo permiten.

Tus comandos reciben tres variables: `VYRON_TARGET`, `VYRON_COMMIT` y `VYRON_VERSION`, la etiqueta de ese commit. Un valor desconocido queda vacío. Para volver atrás, son los de la versión elegida: a tu comando le toca recuperarla.

### Partir de un modelo

*Herramientas › Flujos › Añadir un despliegue…* propone los comandos de varios servicios: Cloudflare Workers, Docker Compose, Firebase, Fly.io, HOSTRIX, Kubernetes, Netlify, Vercel, o la copia de una carpeta por SSH. El que tiene su archivo en tu proyecto, `fly.toml` por ejemplo, va primero.

- VYRON te muestra las líneas y luego las añade al archivo. No se ejecuta nada, y *Deshacer el cambio* las quita.
- Reléelas: el nombre de la aplicación, la carpeta o la dirección del servidor son para que los adaptes.
- El servicio no está en VYRON: instala su programa e inicia sesión como lo pide. Si no, quita la `#` delante de `keys`: VYRON pedirá la clave y la guardará en el llavero.
- Solo el modelo de HOSTRIX sabe volver a poner una versión anterior. Para los demás, escribe el flujo y nómbralo en `back`.

## Desplegar

1. Abre *Herramientas › Flujos* y elígelo. Bajo su nombre: el destino, lo que está puesto y desde cuándo.
2. *Desplegar…* muestra lo que saldría: la versión, los commits de más, los que desaparecerían, y los archivos cambiados que no están en ningún commit.
3. *Desplegar ahora* ejecuta todos los pasos. Si el proyecto cambió desde la pregunta, no sale nada y VYRON vuelve a preguntar.

Un despliegue nunca empieza solo, ni sigue desde la mitad. Si falla o se detiene en el camino, VYRON dice que lo que está puesto no es seguro.

## Volver a una versión anterior

*Despliegues* muestra los del proyecto, del último al primero. *Volver a ella…*, junto a una versión que salió bien, hace la misma pregunta y luego ejecuta el flujo nombrado por `back`.

## Lo que hay que saber

- VYRON solo conoce lo que salió de este ordenador, los últimos quinientos despliegues. No mira el destino: si otra persona despliega allí, no lo sabe.
- «Terminado» quiere decir que tus comandos terminaron sin error. Añade un paso que compruebe la página, si puedes.
- La clave de un servidor se da con `keys`, nunca en el archivo: consulta [Ejecutar y depurar](run-and-debug.md).
- Sale lo que hay en la carpeta. Un archivo que cambias durante el envío también puede salir.
