# Las herramientas del día a día

[English](../en/everyday-tools.md) · [Français](../fr/everyday-tools.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Todas están en el menú *Herramientas* y en la paleta.

| Herramienta | Tecla | Para |
| --- | --- | --- |
| Regex Lab | | probar una expresión regular en tu texto, leerla en palabras, copiarla para Rust, JavaScript o Python |
| Data Viewer | `Ctrl+Alt+D` | un archivo CSV, TSV o JSON como tabla, con las estadísticas de cada columna |
| Log Lens | `Ctrl+Alt+L` | un registro por nivel y hora, mensajes parecidos agrupados, seguido mientras crece |
| Env Inspector | `Ctrl+Alt+V` | los archivos `.env` lado a lado con las variables que lee el código |
| Code Playground | `Ctrl+Alt+X` | ejecutar un trozo de código sin proyecto |
| Color Studio | `Ctrl+Alt+C` | todos los colores del proyecto, su contraste, los casi gemelos |
| Unicode Guard | `Ctrl+Alt+I` | los caracteres que no son lo que parecen |
| Port Monitor | | qué programa escucha en qué puerto, y los choques |

## Las peticiones HTTP

Un archivo `.http` o `.rest` tiene una píldora **Enviar** en cada petición (o `Ctrl+Alt+Intro`). La respuesta aparece en la pestaña *HTTP* del panel inferior. Se rellenan las variables (`{{host}}`), los entornos (`http-client.env.json`) y la respuesta de otra petición (`{{login.response.body.$.token}}`). Una variable de tu sistema (`{{$processEnv TOKEN}}`) solo se envía con tu acuerdo: primero ves la petición y adónde va.

Lo mismo ocurre con una petición que envía un archivo (`< ./archivo`) privado, como un `.env` o una clave, o un archivo de fuera del proyecto: tu acuerdo vale para ese archivo y ese servidor, hasta que salgas del proyecto.

## Juegos y modelos

- *Game Studio* reconoce Godot, Bevy, macroquad, LÖVE, Phaser, Pygame, Unity o Unreal, ejecuta el juego, muestra las escenas y los recursos, y escribe un pequeño juego para empezar.
- *Model Studio* lee un archivo de modelo sin ejecutarlo (y dice si un pickle lleva código peligroso), calcula la memoria que necesita un modelo, revisa un conjunto de datos y lee curvas de entrenamiento.

## Las bases de datos

Mira [Bases de datos](databases.md).
