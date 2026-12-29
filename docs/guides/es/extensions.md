# Las extensiones

[English](../en/extensions.md) · [Français](../fr/extensions.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Instalar

La pieza de puzle (o *Herramientas › Extensiones*) lista las extensiones instaladas, con sus permisos, un interruptor y un botón para quitarlas, y luego el catálogo que trae VYRON, instalado con un clic. *Instalar desde una carpeta…* toma un `extension.toml` y su `.wasm`, o su `main.ry`.

En *En línea*, *Buscar en línea* lee el catálogo publicado con la web de VYRON: no se envía nada más que las peticiones de sus archivos. Ofrece lo que aún no está aquí; el catálogo está firmado por VYRON, y cada archivo se compara con el SHA-256 que da antes de instalar nada, y una extensión hecha para otra API dice que actualices VYRON o la extensión.

Sus comandos están en la paleta; actúan sobre la selección o la palabra del cursor.

## El catálogo de otra persona

Al final de *En línea*, pega la dirección de un catálogo y pulsa *Añadir este catálogo*. Basta con la de la carpeta, en `https://`. Se lee junto al de VYRON, con las mismas peticiones y nada más.

- VYRON comprueba que cada archivo es el que anuncia el catálogo, no lo que vale. Añade solo los de personas en quienes confías.
- La pregunta de instalación y la tarjeta dicen de qué catálogo viene la extensión.
- Sus actualizaciones vienen del mismo catálogo. Otro solo las ofrece si las firmó el mismo autor.
- No puede tomar el nombre de una extensión de VYRON, ni retirar lo que viene de otra parte.
- *Quitar* lo saca de la lista; lo que viene de él sigue instalado, sin actualizaciones.

A partir de ocho extensiones, un campo las busca por sus palabras. Un proyecto nunca añade un catálogo: la dirección está en tus ajustes, `extensions.catalogs`. Para leer otro catálogo en lugar del de VYRON, en una empresa por ejemplo: `VYRON_CATALOG=https://…/index.json` (su firma se comprueba si la tiene).

## Mantenerlas al día

Si tienes extensiones, VYRON lee este catálogo al arrancar y luego una vez al día, a la vez que busca su propia actualización (Preferencias › Actualizaciones detiene las dos cosas). Cuando una tiene una versión nueva, un mensaje lo dice una vez, un punto marca la pieza de puzle y su ficha la ofrece. No se instala nada sin tu clic.

Si la versión nueva pide más, una ventana muestra aparte lo que es nuevo y lo que ya habías permitido. Una actualización que falla, o que el ordenador corta a medias al apagarse, deja la versión anterior en su sitio, con lo que guarda.

Cuando una extensión se retira del catálogo, por un defecto por ejemplo, VYRON se lo dice al arrancar a quienes la tienen, con el motivo; su tarjeta lo conserva, al principio de la lista. No apaga nada por ti, y ya no propone esa versión.

## Seguras por diseño

Cada extensión se ejecuta en WebAssembly en una caja de arena Wasmtime: sin archivos, sin red, sin reloj, sin procesos, solo lo que conceden sus permisos, pedidos antes de instalar. Se detiene si tarda demasiado o usa demasiada memoria. Se guarda una huella al instalarla: una extensión cambiada después en el disco se desactiva.

La que necesita un servicio de Internet habla con una sola dirección, escrita entera en la ventana que la instala. VYRON hace las peticiones, rechaza cualquier otro lugar y guarda su clave en el llavero: la extensión no la ve nunca. No se le dan los archivos que guardan secretos, y cada petición está en el registro de su tarjeta ([los detalles](extension-services.md)).

La ventana que instala una extensión dice también de quién viene: *Sin firma*, o *Firmada con la clave…*, con signos que comparar con los que publica su autor. Después, una actualización que no está firmada con la misma clave se rechaza ([los detalles](sign-an-extension.md)).

## Lo que hizo con sus permisos

Su tarjeta lo dice, permiso por permiso: nunca, o cuántas veces, cuándo y sobre qué fue la última. Un comando lanzado por ti, solo o por un flujo cuenta igual. Si pide lo que no puede tener, se rechaza, y la tarjeta lo muestra sin que la abras. Cuenta VYRON, no la extensión; no guarda lo que leyó, ni lo que escribió o envió, y al quitarla se borra la cuenta.

## Las que se ejecutan solas

Una extensión puede pedir ejecutarse cuando abres un archivo, o cuando lo guardas, para ordenar un texto por ejemplo. Es un permiso aparte, pedido antes de instalar; una actualización que lo añade vuelve a preguntar. Lo que cambia al guardar se guarda enseguida, y *Deshacer* lo recupera. Ni lo que escribes ni lo que guardas la espera nunca: si escribes mientras trabaja, tu texto se queda como está.

Demasiado lenta, o con tres fallos seguidos, se aparta: un mensaje lo dice, su tarjeta dice por qué, y *Recuperarla* la vuelve a ejecutar.

## Las que necesitan otra

Una extensión puede necesitar otra. Si falta, si es demasiado antigua o está desactivada, VYRON lo dice antes de instalar nada; cuando un catálogo la tiene, un botón la instala primero y luego vuelve a la tuya. Dos extensiones que se piden una a otra se rechazan: solo su autor puede corregirlo. Y antes de quitar una, VYRON nombra las que la usan; se quedan, y sus tarjetas dicen lo que les falta.

En el catálogo están en tres categorías: *Interfaz*, lo que se ve, *Motor*, lo que trabaja sobre el texto, y *Plataforma*, lo que llega a un servicio.

## Su panel

Una extensión puede mostrar un panel a la derecha del código: una lista, un formulario. Pide el permiso para ello, y el panel solo aparece si ejecutas uno de sus comandos, o *Ver su panel* en su tarjeta. VYRON lo dibuja, en tu tema, siempre bajo *Extensión «…»*: diga lo que diga un panel, es la extensión la que habla, nunca VYRON. La cruz lo cierra.

## Escribir una

En Rust, [en Go](extension-in-go.md), o en Rythme, donde no hay nada que construir: bastan dos archivos en una carpeta. [Escribir una extensión](write-an-extension.md) muestra un ejemplo de cada una, lo que puede guardar, y cómo se ejecuta sola; [firmarla](sign-an-extension.md) antes de darla pide un comando.

Para necesitar otra, o elegir su categoría, su `extension.toml` lo dice:

```toml
api = "1.7"
category = "engine"

[needs]
"nora.lists" = ">=1.2"
```

A la izquierda el identificador, a la derecha las versiones que sirven. `category` vale `ui`, `engine` o `platform`; sin ella, lo dicen sus permisos: un servicio la pone en *Plataforma*, un panel en *Interfaz*. Una extensión todavía no puede llamar a otra: solo dice que no sirve de nada sin ella.
