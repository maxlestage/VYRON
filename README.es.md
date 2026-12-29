# VYRON — The IDE that understands your code.

[English](README.md) · [Français](README.fr.md) · **Español**

![El logotipo de VYRON](assets/icons/vyron-128.png)

**VYRON** es un editor de código escrito en Rust, para Linux, Windows y macOS. Te ayuda a escribir, ejecutar y entender el código, no depende de ningún otro editor y guarda tu trabajo en tu ordenador.

**Sitio:** https://maxlestage.github.io/VYRON/ · **Pruébalo:** [instala una versión de prueba](docs/guides/es/install.md)

VYRON ya se usa, pero todavía no hay ninguna versión oficial publicada: cada cambio da una versión de prueba. La [hoja de ruta](docs/feuille-de-route-4.0.md) (en francés) cuenta diez fases; la primera, la fase 0, está en curso: acabar lo empezado y corregir los defectos conocidos.

## Lo que hace

- **Herramientas que leen tu proyecto**: su salud desde la pantalla de inicio y día a día, sus puntos calientes, quién sabe qué, las dependencias, las bases de datos, la seguridad. [Entender un proyecto](docs/guides/es/understand-a-project.md)
- **Un editor propio**, rápido con archivos grandes: varios cursores, plegado, vista dividida, 77 lenguajes coloreados, 35 temas. [Editar el código](docs/guides/es/edit.md)
- **Servidores de lenguaje** para unos sesenta lenguajes, instalados cuando lo pides, **y un depurador** para Rust, C, C++, Python, Go, Rythme, JavaScript y TypeScript. [Lenguajes](docs/guides/es/languages.md), [ejecutar y depurar](docs/guides/es/run-and-debug.md)
- **Git en el editor**: los cambios en el margen, un solo cambio preparado, el historial, el rebase, los conflictos. [Git](docs/guides/es/git.md)
- **Proyectos en línea**: un proyecto se elige en la lista de los tuyos (GitHub, GitLab, Gitea, Forgejo, Bitbucket, Azure DevOps) o se abre con su dirección, y se publica sin clonarlo, aunque otros lo hayan cambiado mientras tanto. Los proyectos guardados en tu ordenador están en una lista: los actualizas o los quitas sin perder tu trabajo. Conectarse y publicar aún no se han probado con una cuenta real, ni abrir un proyecto en los sitios reales de Forgejo, Bitbucket y Azure DevOps. [Git](docs/guides/es/git.md)
- **Solicitudes de fusión** de GitHub, GitLab, Gitea y Forgejo: leídas archivo por archivo, comentadas en la línea, aprobadas, fusionadas tras tu acuerdo. Probadas en sitios imitados, aún no con una cuenta real. [Solicitudes de fusión](docs/guides/es/merge-requests.md)
- **Un equipo, con un servidor tuyo** (`vyron-server`): quién está ahora en el proyecto, y sus notas reunidas en el momento en que se escriben, los archivos que hizo, una consola para el teléfono, y ordenadores que lanzan sus flujos. VYRON funciona sin él. Probado en un solo ordenador, aún no por un equipo real. [Trabajar en equipo](docs/guides/es/team.md)
- **La IA que elijas**, gratuita, local o de pago, y un agente que prueba sus correcciones con los tests. [IA](docs/guides/es/ai.md)
- **Ayuda en todas partes**: `F1` abre la guía dentro de VYRON, en francés, inglés o español.

## Guías

Una guía corta por tarea.

**Empezar**

- [Instalar VYRON](docs/guides/es/install.md)
- [Primeros pasos](docs/guides/es/first-steps.md)
- [Ajustes, temas y comodidad](docs/guides/es/settings.md)

**Escribir**

- [Editar el código](docs/guides/es/edit.md)
- [Orientarte](docs/guides/es/find.md)
- [Escribir Markdown](docs/guides/es/markdown.md)
- [Editar con Neovim](docs/guides/es/neovim.md)

**Construir y entregar**

- [Lenguajes y servidores de lenguaje](docs/guides/es/languages.md)
- [Ejecutar, probar y depurar](docs/guides/es/run-and-debug.md)
- [Los tests](docs/guides/es/tests.md)
- [Desplegar, y volver atrás](docs/guides/es/deploy.md)
- [Trabajar con Git](docs/guides/es/git.md)
- [Solicitudes de fusión](docs/guides/es/merge-requests.md)
- [Trabajar en equipo](docs/guides/es/team.md)
- [Trabajar en otro ordenador](docs/guides/es/another-computer.md) (prueba)
- [Trabajar en el contenedor del proyecto](docs/guides/es/dev-container.md) (comienzo)
- [Trabajar con la IA](docs/guides/es/ai.md)

**Ir más allá**

- [Entender un proyecto](docs/guides/es/understand-a-project.md)
- [Las herramientas del día a día](docs/guides/es/everyday-tools.md)
- [Bases de datos](docs/guides/es/databases.md)
- [Revisar la seguridad](docs/guides/es/security.md)
- [Las extensiones](docs/guides/es/extensions.md)
- [Tu primera extensión](docs/guides/es/first-extension.md)
- [Escribir una extensión](docs/guides/es/write-an-extension.md)
- [Una extensión en Go](docs/guides/es/extension-in-go.md)
- [Mostrar un panel desde una extensión](docs/guides/es/extension-panels.md)
- [Una extensión como paso de un flujo](docs/guides/es/extension-checks.md)
- [Una extensión que habla con un servicio](docs/guides/es/extension-services.md)
- [Una extensión que trae temas](docs/guides/es/extension-themes.md)
- [Firmar una extensión](docs/guides/es/sign-an-extension.md)
- [Proponer una extensión](docs/guides/es/propose-an-extension.md)

**Ayuda y participación**

- [Informar de un error](docs/guides/es/report-a-bug.md)
- [Compilar VYRON y su sitio](docs/guides/es/contribute.md)

## En este repositorio

- `crates/`: VYRON, en Rust (edición 2024), con una interfaz dibujada por egui.
- `site/`: su sitio web, escrito en [Rythme](https://github.com/maxlestage/Rythme) con [Facile](https://github.com/maxlestage/Facile).
- `sdk/`: lo necesario para escribir una extensión en Go.
- `scripts/`: los instaladores, las versiones y las mediciones, en shell y en Python.
- `docs/`: estas guías, la [hoja de ruta](docs/feuille-de-route-4.0.md), la [arquitectura objetivo](docs/architecture-cible.md) y [las cifras del día](docs/chiffres.md) (en francés).

Cada envío se formatea, se revisa y se prueba, y luego se compila para cada sistema; mira [Compilar VYRON y su sitio](docs/guides/es/contribute.md).

© 2026 Maxime Nathan Lestage. Todos los derechos reservados: ver [LICENSE](LICENSE).
