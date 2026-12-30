# Los tests

[English](../en/tests.md) · [Français](../fr/tests.md) · **Español** · [Todas las guías](../../../README.es.md#guías)

## Ejecutarlos

*Entender › Test Radar* (`Ctrl+Alt+Q`) ejecuta los tests y guarda su historia: el test que acaba de romperse, los inestables, los más lentos. Usa la herramienta de tu proyecto, y lee lo que escribe o su informe: `cargo test`, `rythme test`, `facile test`, `go test`, pytest o `unittest`, Jest, Vitest, Mocha, Node, Bun, bats, Maven, Gradle, .NET, PHPUnit, RSpec, Minitest, Swift, Dart, Mix, Zig, CTest y Playwright.

*Ejecutar solo este test* lanza solo el test elegido; *Repetir los que fallan*, solo los que fallaron. Las cifras de arriba siguen siendo las de todos los tests. Si falta un botón, es que la herramienta no sabe nombrar ese test: es el caso de Zig. Un test con varios valores se repite con todos ellos.

Los tests que ejecutas ahí reciben tus variables, claves incluidas; los que ejecuta el agente no reciben tus claves.

En el editor, haz clic en *Ejecutar la prueba* al final de su línea: se ejecuta en el terminal. Con la paleta, *Test Radar: ejecutar el test de esta línea* lanza el test donde está el cursor y muestra su resultado en Test Radar. Un test cuyo nombre se forma durante la ejecución no tiene ese botón.

## Las líneas probadas

*Medir las líneas probadas* ejecuta todos los tests y anota cada línea por la que pasan. El margen del editor muestra después una raya roja junto a una línea nunca probada, y una fina raya verde junto a las demás; *Líneas nunca probadas* da la lista de archivos. *Entender este cambio* dice cuáles acabas de añadir sin que un test pase por ellas. Una línea probada no es una línea comprobada. El ajuste *Líneas probadas por los tests* quita esas rayas.

Funciona con Cargo, Go, pytest, `unittest`, Jest, Vitest, Mocha, Node, Bun, Maven, Gradle, .NET, PHPUnit, Ruby, Swift y Dart. Si falta una herramienta, VYRON lo dice y propone el comando que la instala. En C y C++, funciona en Linux con CMake y GCC: VYRON compila aparte, en `build/covered`, sin tocar tu compilación. Rythme, Facile, bats, Elixir y Zig no saben decirlo.

## Los tests que abren una página

Cuando falla un test de Playwright, Test Radar muestra lo que había en la pantalla: un clic abre la imagen. Pide esas imágenes en `playwright.config` con `use: { screenshot: 'only-on-failure' }`. VYRON guarda una copia en tu ordenador y nunca la envía a un modelo; *Olvidar el historial* las borra.

## Los scripts de Shell

Los scripts de Shell se prueban con bats, cuando el proyecto tiene archivos `.bats`. Para comprobar un script, el agente lo lee con `bash -n`, y con ShellCheck si está instalado: nunca ejecuta el propio script para eso. Windows no tiene un shell de este tipo: Git para Windows trae uno, y VYRON lo usa.
