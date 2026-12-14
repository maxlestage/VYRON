# Éditer avec Neovim

[English](../en/neovim.md) · **Français** · [Español](../es/neovim.md) · [Tous les guides](../../../README.fr.md#guides)

VYRON a son propre éditeur. Si vous vivez dans Neovim, **Préférences › Neovim › Éditer avec Neovim** (ou `Ctrl+Alt+N`) met votre propre Neovim à sa place, dessiné comme Neovide le dessine.

## Votre configuration

VYRON lance votre `nvim --embed` avec votre `init.lua` et tous vos plugins (lazy.nvim, Telescope, LSP, Treesitter…). `NVIM_APPNAME` choisit une autre configuration. Le presse-papiers (`"+y`) fonctionne sans `xclip` ni `pbcopy`.

## Comme dans Neovide

- Chaque fenêtre défile en douceur ; les fenêtres flottantes ont une ombre.
- Le curseur glisse et s'étire, avec les effets `railgun`, `torpedo`, `pixiedust` et d'autres.
- `g:neovide` est défini, et les réglages `g:neovide_*`, `guifont` et le `config.toml` de Neovide s'appliquent.
- Un Neovim lancé ailleurs (`nvim --listen`), ou dans WSL sous Windows, peut aussi servir.

## Dans VYRON

L'explorateur ouvre les fichiers dans Neovim et suit son tampon ; la barre d'état montre son mode. Fermer la fenêtre laisse Neovim demander quoi faire des tampons non enregistrés.
