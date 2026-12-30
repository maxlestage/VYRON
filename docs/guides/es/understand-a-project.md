# Entender un proyecto

[English](../en/understand-a-project.md) · [Français](../fr/understand-a-project.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Estas herramientas leen el proyecto en tu ordenador. La pantalla de inicio de un proyecto abierto empieza por su salud y abre con un clic la búsqueda por significado, *Hotspots*, *Knowledge Map*, *Project Memory* y el agente. El menú *Entender* reúne todas estas vistas; las marcadas *Herramientas* están en el menú de al lado, y la paleta las conoce todas.

## Por dónde empezar

*Entender › Salud del proyecto* lo resume todo, en el orden en que tratarlo: secretos olvidados en el código, dependencias con un fallo conocido, tests que fallan, archivos que ya nadie presente conoce… Cada paso nombra sus archivos, abre su herramienta, y una nota de la A a la E lo resume.

VYRON guarda la nota de cada día en que el proyecto está abierto, en tu ordenador. A partir del segundo día, una curva la muestra durante 90 días; pasa el ratón por un día para ver qué le costó puntos. Una carpeta en la que no confiaste se lee sin Git: su nota es parcial y no se guarda.

La ventana también señala los puntos calientes que empeoran, comparados con un mes antes (o con el primer día conocido, si tiene al menos una semana). Un archivo aparece cuando se dan dos de estas tres señales: cambia más a menudo, ha crecido, o quienes escribieron en él ya no están. Un mensaje lo dice una vez, el día en que VYRON lo descubre. Empeorar no quita puntos por sí solo.

Antes de confirmar, la vista Git dice lo mismo solo de tu cambio, y en qué quedaría la nota: ve a [Entender un cambio](git.md#entender-un-cambio).

## Preguntar dónde está algo

*Entender › Búsqueda por significado*, o la barra bajo la salud del proyecto: haz una pregunta con tus palabras, como «¿Dónde se calcula el precio de un pedido?». VYRON muestra los fragmentos de código más cercanos por su significado, aunque no usen ninguna de esas palabras, y un clic abre el archivo en la línea correcta.

Esta búsqueda necesita un modelo de *embeddings*, que eliges la primera vez. Con [Ollama](https://ollama.com) en tu ordenador, `ollama pull embeddinggemma` lo descarga y tu código no sale de él. Con otro proveedor, la ventana dice a qué dirección van los fragmentos. En todos los casos, los archivos privados (`.env`, claves) se dejan fuera y los secretos reconocidos se ocultan. La primera pregunta hace que el modelo lea todo el proyecto; las siguientes, solo lo que cambió.

El proyecto se lee entero, hasta 100 000 fragmentos (unos tres millones de líneas). La primera lectura de un proyecto grande lleva tiempo: puedes detenerla, lo leído se guarda y la siguiente pregunta sigue desde ahí. Para ir más rápido, indica una carpeta en el campo *En la carpeta*.

El agente usa el mismo modelo cuando busca en el proyecto; no le hace leer más de 4000 fragmentos nuevos por pregunta, y sabe lo que aún no se ha leído. Para dejar de usarlo, tanto él como tú: *Cambiar de modelo* y luego *Dejar de usar un modelo*.

## El código y su historia

| Herramienta | Tecla | Lo que muestra |
| --- | --- | --- |
| Code Timeline | `Ctrl+Alt+T` | cada versión de un archivo, desde Git y tus guardados |
| Hotspots | | los archivos a la vez grandes y cambiados a menudo |
| Knowledge Map | `Ctrl+Alt+H` | quién conoce qué código, y el bus factor |
| Project Graph | `Ctrl+Alt+P` | los archivos y sus imports, con los ciclos; la arquitectura, y lo que la haría más simple; la ficha de un archivo o de una función: su código, su historia, sus pruebas, sus enlaces, sus fallos de seguridad, los agentes que trabajan en él, sus puntos lentos, lo que lo construye |
| ¿Qué puede romperse? | `Alt+Mayús+F12` | antes de cambiar la función del cursor: el código que depende de ella y las pruebas que pasan por ella |
| Code Radar | `Ctrl+Alt+R` | los `TODO` y `FIXME` con su edad, y los secretos olvidados |
| Repo Weight | | lo que hace pesado el repositorio, y qué hacer |

En *Project Graph*, elige un archivo y luego una de sus funciones, o búscala por su nombre. Su ficha muestra su código y los commits que la cambiaron. También dice qué la usa, qué pruebas la prueban, incluso a través de otras funciones, y lo que ella usa. Se lee en tu código, sin IA y sin ejecutar nada. Un «?» marca un enlace incierto: puede ser otra función del mismo nombre. «No se encontró ninguna prueba» significa que VYRON no ve ninguna.

Antes de cambiar una función, pon el cursor en ella y pulsa `Alt+Mayús+F12`: su ficha dice cuántas pruebas pasan por ella, el código que depende de ella y las pruebas que ya fallaban. Si no hay ninguna, escribe una primero.

En el dibujo, un escudo marca un archivo donde *Security Scanner* encuentra un problema, y un cohete un archivo donde un agente trabaja o espera tu acuerdo. La ficha da la línea exacta y lleva a la conversación del agente.

La pestaña *Arquitectura* mira las partes del proyecto: sus crates en Rust, sus carpetas en lo demás. Dice cuántas están enlazadas, cuáles se usan en círculo y qué parte de los archivos puede tocar un cambio. Debajo, VYRON propone archivos que mover o enlaces que cortar. Marca algunos: los números de la columna de al lado dicen qué daría. Nada se modifica; un clic en un enlace abre el archivo que rehacer.

Un proyecto también puede darse sus propias reglas: qué parte nunca usa otra, o solo usa algunas. *Escribir reglas*, en el mismo sitio, crea `.vyron/architecture.toml`, que va con el código:

```toml
format = 1

[[rule]]
from = ["src/ui"]
never = ["src/database"]
why = "La ventana pregunta a los servicios."

[[rule]]
from = ["src/core"]
only = ["src/text"]
```

Un lugar es una carpeta o un archivo, desde la raíz del proyecto; `*` vale cualquier cosa dentro de un nombre (`crates/*/src`). `only` siempre deja que una parte se use a sí misma. Los tests pueden usarlo todo. La pestaña muestra cada enlace que incumple una regla, con su motivo, y un clic lleva a la línea. También avisa cuando una regla nombra una carpeta que no existe: renombrada, o mal escrita, no protege nada. La IA recibe estas reglas antes de escribir, y el paso `check = "architecture"` de un [flujo](../../platform/workflow-engine.md) se detiene si se incumple una.

Más abajo, dos listas:
- *Archivos que hacen varias cosas a la vez*: en cada uno, hay grupos de funciones que nunca se usan entre sí. Cada grupo tiene al menos 100 líneas y podría tener su propio archivo.
- *Datos que pasan de una parte a otra*: para cada tipo, la parte que lo define, las que lo dan y las que lo usan. Un clic muestra dónde. Escribe el nombre de un tipo o de una parte para encontrarlo.

*Comparar con…* pone al lado el último commit, una versión u otra rama, y lista los enlaces que aparecieron y desaparecieron desde entonces.

Una llama marca un archivo con una función que cuesta mucho, una vez medida en *Performance Observatory*, pestaña *Por función*. La ficha también dice qué flujo, o qué trabajo de tu CI, prueba o construye lo que miras, y qué archivo sale de ahí: un clic lleva al paso, o al instalador guardado.

También puedes preguntar a la IA sobre lo que miras: el proyecto, un archivo o una función. Debajo de la respuesta, VYRON enumera los elementos que cita: un clic lleva a ellos. Si no cita ninguno, o inventa uno, se dice.

Cambia el nombre o el lugar de la carpeta de un proyecto: VYRON encuentra su curva de salud, sus tests pasados, el último control de sus dependencias y el índice de la búsqueda por el sentido. Una copia del proyecto empieza sin nada: los dos no se mezclan. Si borras un proyecto y lo clonas de nuevo, VYRON pregunta si es el mismo. La carpeta movida vuelve a pedir tu confianza.

## Dependencias y compilaciones

- *Dependency Guardian* (`Ctrl+Alt+G`): cada dependencia, su última versión y sus fallos conocidos, incluidos los de lo que trae. *Licencias* ordena todos los componentes según lo que pide su licencia, con quién trae cada uno; se leen en tu ordenador, sin enviar nada. *Exportar el SBOM* escribe todo eso en un archivo CycloneDX.
- *Visual Pipeline* (*Herramientas*): la CI del proyecto dibujada como un grafo, con sus últimas veinte ejecuciones en GitHub, GitLab, Gitea o Forgejo, sus registros y sus errores. *Volver a lanzar* pide una cuenta conectada y luego tu acuerdo.
- *Changelog Writer* (*Herramientas*, `Ctrl+Alt+Y`): los commits desde la última etiqueta, ordenados en un registro de cambios; *Preparar la versión…* pone el número en los archivos, confirma y etiqueta ([cómo](git.md#preparar-una-versión)).

## Compartir lo que sabes

- *Project Memory* (`Ctrl+Alt+M`): notas y decisiones, para el proyecto o fijadas a una línea (`Ctrl+Alt+K`), guardadas en `.vyron/memory.json`. El asistente las lee. Tu equipo responde ahí, y *Resolver* saca una nota de la lista sin perderla. Lo que los demás escribieron desde tu última lectura lleva la marca *Nuevo*. Si dos ramas escribieron notas por su lado, VYRON las conserva todas al fusionar, y resuelve él mismo el conflicto de este archivo. *Historia* dice qué fue de cada una, leído en los commits: quién la escribió, qué decía antes, quién la cerró o la quitó.
- *Code Tours* (`Ctrl+Alt+O`): un recorrido por el código, paso a paso, guardado en `.tours/`.
- *Work Journal* (*Herramientas*, `Ctrl+Alt+A`): tus días, guardados en tu ordenador; el resumen diario se escribe solo.
