# VYRON — Code without limits.

[English](README.md) · [Français](README.fr.md) · **Español**

El sitio de presentación de **VYRON**, el IDE profesional de nueva generación escrito exclusivamente en Rust.
El sitio está escrito **únicamente en [Rythme](https://github.com/maxlestage/Rythme)**, con el framework web **[Facile](https://github.com/maxlestage/Facile)**.

**En línea:** https://vyron-553d4a29519e.herokuapp.com/ (Heroku) · https://maxlestage.github.io/VYRON/ (GitHub Pages)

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

## Trabajar solo desde el móvil

Edita un archivo en github.com (o en la app de GitHub) y haz commit en cualquier rama.
Todo lo demás es automático:

1. **La CI** instala Rythme y Facile. Ejecuta `facile check site` y `facile test site`, y luego prueba la exportación estática.
2. Si todo pasa, la rama **se fusiona sola en `master`**. Una rama cuyo nombre empieza por `wip/` solo se prueba.
3. **GitHub Pages** se publica desde `master`.

### Una sola vez

- *Settings → Pages → Source*: **GitHub Actions**.
- *Heroku*: el sitio también lo sirve Facile en Heroku (app `vyron`). `scripts/deploy-heroku.sh` pone el programa `facile` listo para usar y el sitio en un slug, y lo envía por la Platform API: no se compila nada en Heroku.
  - Para que cada actualización de `master` se despliegue, añade el secreto `HEROKU_API_KEY` en *Settings → Secrets and variables → Actions*. Para obtenerlo, abre Heroku y luego *Account settings → API Key*.
  - La variable `HEROKU_APP_NAME` es opcional.

## En un ordenador (opcional)

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile test site
scripts/export-pages.sh  # exportación estática en dist/
```

© 2026 Maxime Nathan Lestage
