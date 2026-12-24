# Lenguajes y servidores de lenguaje

[English](../en/languages.md) · [Français](../fr/languages.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

VYRON colorea por sí mismo 77 lenguajes, de Rust, Python y TypeScript a SQL, Dockerfile, GDScript y WGSL. El JSON se lee sin ningún servidor: los errores se explican, `Mayús+Alt+F` le da formato.

## Los servidores de lenguaje

Un servidor de lenguaje lee tu código como el compilador. VYRON inicia uno por proyecto al abrir un archivo: rust-analyzer, Pyright, gopls, el servidor de Rythme, clangd, typescript-language-server y los de unos sesenta lenguajes.

**¿Falta uno?** Un aviso lo dice y propone **Instalar**: el comando adecuado para tu ordenador se ejecuta en el terminal, y el servidor arranca en cuanto está. *Más tarde* lo calla.

En Python, Pyright lee lo que está instalado en el entorno del proyecto (`.venv`, `venv` o `env`).

## Lo que aporta

- Los errores mientras escribes, listados en *Problemas* (`Ctrl+Mayús+M`); `F8` va al siguiente.
- Sugerencias (`Ctrl+Espacio`) y la firma de la llamada.
- `Ctrl+.` propone correcciones: importar un nombre, extraer una función…
- `F2` renombra en todas partes; renombrar un archivo en el explorador actualiza sus imports.
- `Mayús+Alt+F` da formato (o al guardar: *Formatear al guardar*); `Mayús+Alt+O` ordena los imports. El servidor de Python no da formato: una vez instalado `ruff` (en el entorno del proyecto o en el ordenador), VYRON lo usa. Para los scripts de Shell, ShellCheck encuentra los errores y `shfmt` da formato: VYRON dice cuál falta y cómo instalarlo.
- Indicaciones grises en el texto (tipos, nombres de parámetros) y, al final de la línea de un `main` o de un test, con qué ejecutarlo.
- `F12`, `Mayús+F12`, `Ctrl+F12`, `Mayús+Alt+H` llevan a la definición, los usos, las implementaciones, las llamadas.

Cada uno se desactiva en las preferencias (`editor.inlay_hints`, `editor.code_lens`…).

## Sin servidor

En Rust, en Rythme, en Go y en Python, el propio VYRON propone ejecutar el programa o un test, al final de su línea; un script cuya primera línea dice qué lo ejecuta (`#!/bin/sh`, `#!/usr/bin/env python3`…) se ejecuta desde esa línea.

Se proponen las palabras de los archivos abiertos, las rutas se completan en las cadenas y los enlaces, y un archivo soltado con `Mayús` pulsada se escribe como lo quiere el lenguaje (`<img src="…">`, `import … from "…"`).
