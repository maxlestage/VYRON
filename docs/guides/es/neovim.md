# Editar con Neovim

[English](../en/neovim.md) · [Français](../fr/neovim.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

VYRON tiene su propio editor. Si vives en Neovim, **Preferencias › Neovim › Editar con Neovim** (o `Ctrl+Alt+N`) pone tu propio Neovim en su lugar, dibujado como lo dibuja Neovide.

## Tu configuración

VYRON ejecuta tu `nvim --embed` con tu `init.lua` y todos tus plugins (lazy.nvim, Telescope, LSP, Treesitter…). `NVIM_APPNAME` elige otra configuración. El portapapeles (`"+y`) funciona sin `xclip` ni `pbcopy`.

## Como en Neovide

- Cada ventana se desplaza con suavidad; las ventanas flotantes tienen sombra.
- El cursor se desliza y se estira, con los efectos `railgun`, `torpedo`, `pixiedust` y otros.
- `g:neovide` está definido, y se aplican los ajustes `g:neovide_*`, `guifont` y el `config.toml` de Neovide.
- También sirve un Neovim iniciado en otro sitio (`nvim --listen`), o dentro de WSL en Windows.

## Dentro de VYRON

El explorador abre los archivos en Neovim y sigue su búfer; la barra de estado muestra su modo. Al cerrar la ventana, Neovim pregunta qué hacer con los búferes sin guardar.
