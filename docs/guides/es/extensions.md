# Las extensiones

[English](../en/extensions.md) · [Français](../fr/extensions.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Instalar

La pieza de puzle (o *Herramientas › Extensiones*) lista las extensiones instaladas, con sus permisos, un interruptor y un botón para quitarlas, y luego el catálogo que trae VYRON, instalado con un clic. *Instalar desde una carpeta…* toma un `extension.toml` y su `.wasm`.

Sus comandos están en la paleta; actúan sobre la selección o la palabra del cursor.

## Seguras por diseño

Cada extensión es un módulo WebAssembly en una caja de arena Wasmtime: sin archivos, sin red, sin reloj, sin procesos, solo lo que conceden sus permisos, pedidos antes de instalar. Se detiene si tarda demasiado o usa demasiada memoria. Se guarda una huella al instalarla: una extensión cambiada después en el disco se desactiva.

## Escribir una

El SDK de Rust está en `crates/vyron-extension-sdk`, sin dependencias; las extensiones de `extensions/` sirven de ejemplo.

```sh
scripts/build-extensions.sh
```

Luego *Instalar desde una carpeta…* en VYRON. Lo que la extensión registra aparece en su tarjeta y en el panel *Salida*.
