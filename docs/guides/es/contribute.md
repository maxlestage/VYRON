# Compilar VYRON y su sitio

[English](../en/contribute.md) · [Français](../fr/contribute.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## El repositorio

```
crates/      VYRON, en Rust, con una interfaz dibujada por egui
extensions/  las extensiones del catálogo
themes/      los 35 temas
site/        el sitio, en Rythme con Facile
packaging/   de qué están hechos los instaladores
scripts/     instaladores, versiones, mediciones: en shell, los que calculan en Python
docs/        las guías y la hoja de ruta
```

## En qué lenguaje escribir

- **Rust**: la aplicación y su motor.
- **Rythme**: el sitio, las extensiones y las nuevas herramientas donde es más corto y más preciso.
- **Python**: los scripts del repositorio que calculan (mediciones, estado de la CI) y las herramientas en torno a los modelos, solo con la biblioteca estándar.
- **Go**: los servicios y los programas de línea de comandos junto a la aplicación. Aún no hay ninguno.
- **Shell**: la instalación, la publicación y las cadenas cortas de comandos.

El primer archivo escrito en un lenguaje llega con sus controles en la CI. Nada se reescribe para cambiar de lenguaje.

`extensions/` contiene las extensiones incluidas en VYRON, en Rust o en Rythme, y `extensions/rythme`, lo que ejecuta las de Rythme. Una extensión en Rythme no necesita compilarse: un `main.ry` junto a su `extension.toml`, como `extensions/lists`; pásale `rythme check`, `rythme fmt --check` y `rythme test`.

Tras un cambio en `extensions/rythme`, en una extensión en Rust o en el SDK, ejecuta `scripts/build-extensions.sh`: la CI rechaza un módulo que no es la compilación de su fuente. Si cambias la versión de Rythme, relee también la lista `NOT_HERE` de `extensions/rythme/src/lib.rs`, las funciones que una extensión no tiene.

La CI controla los scripts con ShellCheck y los workflows con actionlint; una excepción se escribe con su motivo al lado.

## Compilar y probar

```sh
cargo run -p vyron-app --release
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace
cargo deny check
python3 -B -W error -m unittest discover -s scripts/tests
```

Cada envío comprueba el formato, las dependencias (`cargo deny`: ningún fallo conocido, ninguna versión retirada, las licencias y fuentes de `deny.toml`), pasa Clippy, los tests de los scripts de Python y los de VYRON (algunos manejan la ventana: clics, teclas, escritura), y luego compila VYRON y sus instaladores para Linux, Windows y macOS.

En VYRON, *Ejecutar una tarea…* muestra también los controles del sitio y de los scripts (`.vyron/tasks.toml`). *Flujos* lo hace todo en un gesto, del formato al programa (`vyron.workflow.toml`).

[La estrategia de tests](../../quality/test-strategy.md) (en francés) dice qué debe demostrar VYRON, y con qué test: un test renombrado o un punto nuevo se escribe también ahí.

`scripts/mesures.sh ruta/a/vyron` mide el procesador, la memoria y el tiempo de los fotogramas con archivos de prueba; `scripts/delais.py`, el tiempo que espera una persona, con [sus objetivos](../../quality/performance-targets.md) (en francés); `scripts/mesures-site.py` rehace las cifras de la página de rendimiento del sitio (`site/mesures.json`), que la CI sustituye por las de cada versión compilada; `scripts/chiffres.sh > docs/chiffres.md` vuelve a contar los commits, los crates, las líneas y los tests.

La CI queda en rojo si un programa pesa más de un 3 % por encima del tamaño guardado en `packaging/tailles.txt`: si tiene un motivo para crecer, escribe ahí su nuevo tamaño.

También falla si un crate depende de una capa superior a la suya: las capas están dibujadas en `docs/architecture-cible.md`, donde cada crate nuevo necesita su lugar.

Un [contrato](../../architecture/api-contracts.md) que cambia (la interfaz de las extensiones, un archivo que VYRON guarda…) pide una nueva versión, y cada [amenaza conocida](../../security/threat-model.md) conserva la prueba que la detiene: si no, la CI queda en rojo y dice qué hacer. Ambas páginas están en francés.

## Publicar una versión

```sh
scripts/release.sh 0.2.0           # o 0.3.0-beta.1 para una versión preliminar
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "Version 0.2.0"
git tag v0.2.0
git push origin HEAD v0.2.0
```

Escribe primero las notas bajo `## Unreleased` en `CHANGELOG.md`, en tres idiomas. El script fija la versión, que debe ser superior a la anterior, y pone fecha a esas notas; la página de la versión en GitHub las toma tal cual.

Para la etiqueta, la CI comprueba la versión, compila y prueba todo, y luego publica la release de GitHub con los programas, los instaladores y sus `SHA256SUMS`.

También adjunta `vyron-update.json`, la lista de los archivos que actualizan VYRON, firmada con la clave del secreto `VYRON_UPDATE_KEY`, guardado en el entorno `release` del repositorio (Settings › Environments › release, con una revisión obligatoria): solo el job de release, lanzado por una etiqueta, lo recibe (`cargo run -p vyron-update --example update_key -- ARCHIVO` crea una; su clave pública va en `TRUSTED_KEYS`). Sin ese secreto, la release falla.

El manifiesto caduca un año después de firmarse: un manifiesto antiguo servido en lugar del nuevo ya no se cree. `TRUSTED_KEYS` también contiene una clave de rescate, guardada fuera de línea, que solo firma si la primera se pierde o la roban.

El workflow **Rehearsal** ensaya todo esto sin publicar nada: con una clave hecha para la prueba y un sitio de descarga falso, una versión A se instala y luego se convierte en la versión B en Linux, Windows y macOS. En tu ordenador: `scripts/rehearsal.sh`. Lo que debe cumplirse antes de publicar: [los criterios](https://github.com/maxlestage/VYRON/blob/master/docs/quality/release-criteria.md) (en francés).

## El sitio

El sitio está escrito en [Rythme](https://github.com/maxlestage/Rythme) con [Facile](https://github.com/maxlestage/Facile), en francés, inglés y español.

```sh
curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh
rythme install facile
facile serve site        # http://localhost:3000
facile check site
facile test site
scripts/export-pages.sh  # exportación estática en dist/
```

Desde un móvil: edita un archivo en github.com y confirma en cualquier rama. La CI prueba el sitio; si todo pasa, la rama se fusiona en `master` y se publica GitHub Pages. Una rama cuyo nombre empieza por `wip/` solo se prueba.
