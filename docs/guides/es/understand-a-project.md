# Entender un proyecto

[English](../en/understand-a-project.md) · [Français](../fr/understand-a-project.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

Estas herramientas leen el proyecto en tu ordenador. La pantalla de inicio de un proyecto abierto empieza por su salud y abre con un clic *Hotspots*, *Knowledge Map*, *Project Memory* y el agente. El menú *Entender* reúne todas estas vistas; las marcadas *Herramientas* están en el menú de al lado, y la paleta las conoce todas.

## Por dónde empezar

*Entender › Salud del proyecto* lo resume todo, en el orden en que tratarlo: secretos olvidados en el código, dependencias con un fallo conocido, tests que fallan, archivos que ya nadie presente conoce… Cada paso nombra sus archivos, abre su herramienta, y una nota de la A a la E lo resume.

## El código y su historia

| Herramienta | Tecla | Lo que muestra |
| --- | --- | --- |
| Code Timeline | `Ctrl+Alt+T` | cada versión de un archivo, desde Git y tus guardados |
| Hotspots | | los archivos a la vez grandes y cambiados a menudo |
| Knowledge Map | `Ctrl+Alt+H` | quién conoce qué código, y el bus factor |
| Project Graph | `Ctrl+Alt+P` | los archivos y sus imports, con los ciclos |
| Code Radar | `Ctrl+Alt+R` | los `TODO` y `FIXME` con su edad, y los secretos olvidados |
| Repo Weight | | lo que hace pesado el repositorio, y qué hacer |

## Dependencias y compilaciones

- *Dependency Guardian* (`Ctrl+Alt+G`): cada dependencia, su última versión y sus fallos conocidos; *Exportar el SBOM* escribe un archivo CycloneDX.
- *Visual Pipeline* (*Herramientas*): la CI del proyecto dibujada como un grafo, con su última ejecución en GitHub.
- *Changelog Writer* (*Herramientas*, `Ctrl+Alt+Y`): los commits desde la última etiqueta, ordenados en un registro de cambios.

## Compartir lo que sabes

- *Project Memory* (`Ctrl+Alt+M`): notas y decisiones, para el proyecto o fijadas a una línea (`Ctrl+Alt+K`), guardadas en `.vyron/memory.json`. El asistente las lee.
- *Code Tours* (`Ctrl+Alt+O`): un recorrido por el código, paso a paso, guardado en `.tours/`.
- *Work Journal* (*Herramientas*, `Ctrl+Alt+A`): tus días, guardados en tu ordenador; el resumen diario se escribe solo.
