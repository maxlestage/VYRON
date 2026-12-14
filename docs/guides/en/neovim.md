# Edit with Neovim

**English** · [Français](../fr/neovim.md) · [Español](../es/neovim.md) · [All guides](../../../README.md#guides)

VYRON has its own editor. If you live in Neovim, **Preferences › Neovim › Edit with Neovim** (or `Ctrl+Alt+N`) puts your own Neovim in its place, drawn as Neovide draws it.

## Your configuration

VYRON runs your `nvim --embed` with your `init.lua` and all your plugins (lazy.nvim, Telescope, LSP, Treesitter…). `NVIM_APPNAME` picks another configuration. The clipboard (`"+y`) works without `xclip` or `pbcopy`.

## As in Neovide

- Each window scrolls smoothly; floating windows have a shadow.
- The cursor glides and stretches, with the `railgun`, `torpedo`, `pixiedust` effects and others.
- `g:neovide` is set, and the `g:neovide_*` settings, `guifont` and Neovide's `config.toml` apply.
- A Neovim running elsewhere (`nvim --listen`), or inside WSL on Windows, can be used too.

## Inside VYRON

The explorer opens files in Neovim and follows its buffer; the status bar shows its mode. Closing the window lets Neovim ask about unsaved buffers.
