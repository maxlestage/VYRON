# Tests

**English** · [Français](../fr/tests.md) · [Español](../es/tests.md) · [All guides](../../../README.md#guides)

## Run them

*Understand › Test Radar* (`Ctrl+Alt+Q`) runs the tests and keeps their history: the test that just broke, the flaky ones, the slowest. It uses the tool of your project, and reads what it writes or its report: `cargo test`, `rythme test`, `facile test`, `go test`, pytest or `unittest`, Jest, Vitest, Mocha, Node, Bun, bats, Maven, Gradle, .NET, PHPUnit, RSpec, Minitest, Swift, Dart, Mix, Zig, CTest and Playwright.

*Run this test alone* runs only the test chosen; *Run the failed ones again*, only those that failed. The figures at the top stay those of all the tests. A button that is not there means that the tool cannot name this test: so it is with Zig. A test with several values runs again with all of them.

The tests you run there receive your variables, keys included; those the agent runs do not receive your keys.

In the editor, click *Run the test* at the end of its line: it runs in the terminal. From the palette, *Test Radar: Run the Test at This Line* runs the one the caret is in and shows its result in Test Radar. A test whose name is made while it runs has no such button.

## The lines tried

*Measure the lines tried* runs all the tests and notes each line they go through. The margin of the editor then shows a red bar beside a line never tried, and a thin green one beside the others; *Lines never tried* lists the files. *Understand this change* says which ones you just added that no test runs. A line tried is not a line checked. The setting *Lines tried by the tests* takes these bars away.

It works with Cargo, Go, pytest, `unittest`, Jest, Vitest, Mocha, Node, Bun, Maven, Gradle, .NET, PHPUnit, Ruby, Swift and Dart. When a tool is missing, VYRON says so and offers the command that installs it. In C and C++, it works on Linux with CMake and GCC: VYRON builds aside, in `build/covered`, and leaves your own build alone. Rythme, Facile, bats, Elixir and Zig cannot tell.

## The tests that open a page

When a test of Playwright fails, Test Radar shows what was on the screen: a click opens the picture. Ask for these pictures in `playwright.config` with `use: { screenshot: 'only-on-failure' }`. VYRON keeps a copy on your computer and never sends it to a model; *Forget the history* erases them.

## Shell scripts

Shell scripts are tested with bats, when the project has `.bats` files. To check a script, the agent reads it with `bash -n`, and with ShellCheck when it is installed: it never runs the script itself for that. Windows has no shell of this kind: Git for Windows brings one, and VYRON uses it.
