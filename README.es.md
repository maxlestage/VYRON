# VYRON — Code without limits.

[English](README.md) · [Français](README.fr.md) · **Español**

**VYRON**, el IDE profesional de nueva generación escrito exclusivamente en Rust (`crates/`), y su sitio de presentación (`site/`).
El sitio está escrito **únicamente en [Rythme](https://github.com/maxlestage/Rythme)**, con el framework web **[Facile](https://github.com/maxlestage/Facile)**.

**En línea:** https://maxlestage.github.io/VYRON/

## Qué contiene

- **16 páginas por idioma**: el inicio, 13 páginas (funciones, lenguajes, herramientas, IA, extensiones, exclusivas, arquitectura, rendimiento, seguridad, descarga, hoja de ruta, FAQ, acerca de), el aviso legal y la privacidad. Cada página tiene su color, una cabecera animada y enlaces a las páginas anterior y siguiente.
- **3 idiomas**: francés (`/`), inglés (`/en/`) y español (`/es/`), con `hreflang`, un sitemap y una página 404 traducida.
- **Mobile first**, sin desplazamiento horizontal en ningún ancho (comprobado de 320 px a escritorio).
- **Muchas animaciones**, solo en CSS: transiciones entre páginas (View Transitions), donde el icono de una tarjeta vuela hacia la cabecera de su página; aurora, estrellas, letras en 3D, escritura, contadores, apariciones al desplazarse, indicadores, órbitas y cinta animada. Todas se detienen con `prefers-reduced-motion`.
- **4 islas vivas escritas en Rythme**, compiladas a WebAssembly por Facile:
  - un editor que escribe Rust, RYTHME y Python, con sugerencias de IA y compilación;
  - una paleta de comandos;
  - un asistente de IA que propone un diff;
  - un selector de temas.
- **PWA**: un manifiesto, un service worker, un modo sin conexión e iconos instalables.
- **Un footer completo**: producto, funciones, desarrolladores, ecosistema, plataformas, páginas legales y selector de idioma.

## El software (fase 1 — Fundamentos)

VYRON en sí está en `crates/`, en Rust (edición 2024, Rust 1.100), con una interfaz dibujada por **egui**.

```
crates/
  vyron-core        comandos, atajos, lenguajes, registro, textos fr / en / es
  vyron-editor      el motor de texto propio de VYRON: una cuerda equilibrada, selecciones, historial
  vyron-settings    ajustes TOML (usuario, luego proyecto), temas, carpetas recientes
  vyron-filesystem  árbol del proyecto, UTF-8 / UTF-16, LF / CRLF, guardado atómico, hilo de archivos
  vyron-ui          la ventana: menús, explorador, pestañas, editor, paneles, paleta, preferencias
  vyron-app         el programa `vyron`
themes/             VYRON Dark, VYRON Light, VYRON Aurora
```

Lo que ya funciona: abrir una carpeta o archivos (también arrastrando), recorrer el proyecto, editar con deshacer y rehacer, guardar sin dejar nunca un archivo a medias, conservar la codificación y los finales de línea de cada archivo, la paleta de comandos (`Ctrl+Mayús+P`), las preferencias, tres temas, tres idiomas, paneles que se redimensionan y se ocultan, una confirmación antes de perder cambios. Los lugares de las fases siguientes (terminal, Git, depurador, IA…) ya están en la ventana, cada uno indicando la fase que lo trae.

En cada envío, la CI comprueba el formato, ejecuta Clippy y las pruebas (incluidas pruebas que manejan la ventana: clics, teclas, escritura) y compila VYRON para **Linux, Windows y macOS (Apple silicon e Intel)**. Los programas se adjuntan a la ejecución, en *Actions → CI → Artifacts*.

## Trabajar solo desde el móvil

Edita un archivo en github.com (o en la app de GitHub) y haz commit en cualquier rama.
Todo lo demás es automático:

1. **La CI** instala Rythme y Facile. Ejecuta `facile check site` y `facile test site`, y luego prueba la exportación estática.
2. Si todo pasa, la rama **se fusiona sola en `master`**. Una rama cuyo nombre empieza por `wip/` solo se prueba.
3. **GitHub Pages** se publica desde `master`.

### Una sola vez

- *Settings → Pages → Source*: **GitHub Actions**.

## En un ordenador (opcional)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # exportación estática en dist/
```

© 2026 Maxime Nathan Lestage. Todos los derechos reservados: ver [LICENSE](LICENSE).
