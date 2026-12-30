use super::*;
use std::fmt::Write;

/// A project whose files are there, empty.
fn project(name: &str, files: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-builds-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for file in files {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }
    dir
}

fn read(output: &str, folder: &Path, root: &Path) -> Vec<Problem> {
    let mut reader = Reader::default();
    output.lines().for_each(|line| reader.line(line));
    reader.finish(folder, root, false).0
}

/// What is read of an output, a line for each problem. `$ROOT` is the folder.
fn said(name: &str, files: &[&str], output: &str) -> String {
    let root = project(name, files);
    let output = output.replace("$ROOT", &root.to_string_lossy());
    let problems = read(&output, &root, &root);
    let mut text = String::new();
    for p in &problems {
        let here = if p.path(&root).is_some() { "" } else { "? " };
        let weight = if p.weight == Weight::Error { "E" } else { "W" };
        let (file, line, column) = (&p.file, p.line, p.column);
        let _ = writeln!(
            text,
            "{here}{weight} {file}:{line}:{column} {}|{}",
            p.code, p.message
        );
    }
    let _ = std::fs::remove_dir_all(root);
    text
}

#[test]
fn reads_rust_and_rythme() {
    let output = "\
   Compiling shop v0.1.0 ($ROOT)
error[E0308]: mismatched types
 --> src/till.rs:2:5
  |
1 | pub fn total() -> i32 {
  |                   --- expected `i32` because of return type
2 |     \"a\"
  |     ^^^ expected `i32`, found `&str`

warning: unused variable: `unused`
 --> src/main.rs:3:9
  |
3 |     let unused = 3;
  |         ^^^^^^ help: if this is intentional, prefix it with an underscore: `_unused`

For more information about this error, try `rustc --explain E0308`.
warning: `shop` (bin \"shop\") generated 1 warning
error: could not compile `shop` (bin \"shop\") due to 1 previous error; 1 warning emitted
";
    let files = ["src/till.rs", "src/main.rs"];
    let wanted = "E src/till.rs:2:5 E0308|mismatched types\n\
                  W src/main.rs:3:9 |unused variable: `unused`\n";
    assert_eq!(said("rust", &files, output), wanted);

    let rythme = "error[E001]: expected an expression, found the end of the code\n \
                  --> a.ry:3:1\n  |\n3 | \n  | ^ expected an expression here\n\n✗ a.ry: 1 error(s)\n";
    let wanted = "E a.ry:3:1 E001|expected an expression, found the end of the code\n";
    assert_eq!(said("rythme", &["a.ry"], rythme), wanted);
}

/// The linker says no place: what it says is kept when nothing else is.
#[test]
fn what_has_no_place_is_kept_when_nothing_has_one() {
    let link = "error: linking with `cc` failed: exit status: 1\n  |\n  = note: some arguments\n\
                error: could not compile `shop` (bin \"shop\") due to 1 previous error\n";
    let wanted = "? E :0:0 |linking with `cc` failed: exit status: 1\n";
    assert_eq!(said("link", &[], link), wanted);
    let c = "/usr/bin/ld: main.o: in function `main':\n\
             main.c:(.text+0x1e): undefined reference to `total'\n\
             collect2: error: ld returned 1 exit status\n";
    let wanted = "? E :0:0 |main.c:(.text+0x1e): undefined reference to `total'\n";
    assert_eq!(said("ld", &["main.c"], c), wanted);
}

#[test]
fn reads_go() {
    let output = "# example.com/shop/till\n\
                  till/till.go:3:27: cannot use \"a\" as int value in return statement\n\
                  # example.com/shop\n./main.go:6:2: declared and not used: x\n\
                  vet: ./main.go:7:14: undefined: total\n";
    let wanted = "E till/till.go:3:27 |cannot use \"a\" as int value in return statement\n\
                  E main.go:6:2 |declared and not used: x\n\
                  E main.go:7:14 |undefined: total\n";
    assert_eq!(said("go", &["main.go", "till/till.go"], output), wanted);
}

#[test]
fn reads_c_from_make_cmake_and_visual_c() {
    let output = "\
cc -Wall -c src/main.c -o main.o
src/main.c: In function 'total':
src/main.c:2:31: error: 'b' undeclared (first use in this function)
    2 | int total(int a) { return a + b; }
      |                               ^
src/main.c:2:31: note: each undeclared identifier is reported only once
src/main.c:3:22: warning: unused variable 'unused' [-Wunused-variable]
$ROOT/src/main.c:2:31: error: 'b' undeclared (first use in this function)
make: *** [Makefile:2: all] Error 1
";
    let wanted = "E src/main.c:2:31 |'b' undeclared (first use in this function)\n\
                  W src/main.c:3:22 |unused variable 'unused' [-Wunused-variable]\n";
    assert_eq!(said("c", &["src/main.c", "Makefile"], output), wanted);

    // On a computer in French, and from the folder `make` goes to.
    let french = "make[1] : on entre dans le répertoire « $ROOT/lib »\n\
                  till.c:2:31: erreur: « b » non déclaré\n\
                  till.c:3:5: attention : variable « x » inutilisée\n\
                  make[1] : on quitte le répertoire « $ROOT/lib »\n\
                  main.c:4:1: error: wrong\n";
    let wanted = "E lib/till.c:2:31 |« b » non déclaré\n\
                  E main.c:4:1 |wrong\n\
                  W lib/till.c:3:5 |variable « x » inutilisée\n";
    let files = ["lib/till.c", "lib/main.c", "main.c"];
    assert_eq!(said("make", &files, french), wanted);

    let cmake = "-- Detecting C compile features - done\n\
                 CMake Error at CMakeLists.txt:4 (message):\n  The till is missing\n\n\n\
                 -- Configuring incomplete, errors occurred!\n";
    let wanted = "E CMakeLists.txt:4:0 |The till is missing\n";
    assert_eq!(said("cmake", &["CMakeLists.txt"], cmake), wanted);

    let ninja = "../src/main.c(3): error C2065: 'b': undeclared identifier\n";
    let wanted = "E src/main.c:3:0 C2065|'b': undeclared identifier\n";
    assert_eq!(said("ninja", &["src/main.c"], ninja), wanted);
}

#[test]
fn reads_typescript_and_the_bundlers() {
    let output = "\
a.ts(1,7): error TS2322: Type 'string' is not assignable to type 'number'.
\u{1b}[96mb.ts\u{1b}[0m:\u{1b}[93m2\u{1b}[0m:\u{1b}[93m18\u{1b}[0m - \u{1b}[91merror\u{1b}[0m\u{1b}[90m TS2552: \u{1b}[0mCannot find name 'totl'.

\u{1b}[7m2\u{1b}[0m export const x = totl;
✘ [ERROR] Could not resolve \"./till\"

    src/a.ts:3:8:
      3 │ import \"./till\"
src/b.ts (4:9): \"total\" is not exported by \"src/till.ts\", imported by \"src/b.ts\".
[!] RollupError: src/b.ts (6:13): Expression expected
ERROR in ./src/a.ts 5:2-9
Module not found: Error: Can't resolve './bag'
";
    let files = ["a.ts", "b.ts", "src/a.ts", "src/b.ts"];
    let wanted = "\
E a.ts:1:7 TS2322|Type 'string' is not assignable to type 'number'.
E b.ts:2:18 TS2552|Cannot find name 'totl'.
E src/a.ts:3:8 |Could not resolve \"./till\"
E src/b.ts:4:9 |\"total\" is not exported by \"src/till.ts\", imported by \"src/b.ts\".
E src/b.ts:6:13 |Expression expected
E src/a.ts:5:2 |Module not found: Error: Can't resolve './bag'
";
    assert_eq!(said("ts", &files, output), wanted);

    // What webpack 5.114 writes, and its loader of TypeScript.
    let webpack = "\
./src/a.js 44 bytes [built] [code generated] [1 error]

ERROR[ERR_WEBPACK_MODULE_PARSE] in ./src/a.js 2:13
Module parse failed: Unexpected token (2:13)
File was parsed as module type 'javascript/auto'.
> 2 |   return n * ;
    |              ^
 @ ./src/index.js 1:0-34 3:12-17

ERROR in $ROOT/src/a.ts
./src/a.ts 1:6-7
[tsl] ERROR in $ROOT/src/a.ts(1,7)
      TS2322: Type 'string' is not assignable to type 'number'.

webpack 5.114.5 compiled with 2 errors in 304 ms
";
    let wanted = "\
E src/a.js:2:13 |Module parse failed: Unexpected token (2:13)
E src/a.ts:1:7 |TS2322: Type 'string' is not assignable to type 'number'.
";
    let files = ["src/a.js", "src/a.ts", "src/index.js"];
    assert_eq!(said("webpack", &files, webpack), wanted);

    // Vite 8, which builds with Rolldown: what it says before it fails is not
    // why it did.
    let vite = "\
[EVAL] Use of direct `eval` function is strongly discouraged.
   ╭─[ src/a.js:2:3 ]
   │
 2 │   eval(\"1\");
───╯

✗ Build failed in 37ms
error during build:
  Build failed with 2 errors:

  [UNRESOLVED_IMPORT] Could not resolve './missing.js' in src/index.js
     ╭─[ src/index.js:2:21 ]
     │
   2 │ import missing from \"./missing.js\";
  ───╯

  [PARSE_ERROR] Unexpected token
     ╭─[ src/a.js:4:14 ]

      at unwrapBindingResult (file:///shop/node_modules/rolldown/dist/shared/error.mjs:110:128)
[INFO] Nothing is wrong here.
Done.
";
    let wanted = "\
E src/index.js:2:21 UNRESOLVED_IMPORT|Could not resolve './missing.js' in src/index.js
E src/a.js:4:14 PARSE_ERROR|Unexpected token
W src/a.js:2:3 EVAL|Use of direct `eval` function is strongly discouraged.
";
    assert_eq!(said("vite", &files, vite), wanted);

    let rspack = "\
ERROR in ./src/a.js
  × Module parse failed:
  ╰─▶   × JavaScript parse error: Unexpected token ';'
         ╭─[2:13]
       2 │   return n * ;

ERROR in ./src/index.js 2:1-36
  × Module not found: Can't resolve './missing.js' in '/shop/src'
   ╭─[2:0]

Rspack compiled with 2 errors in 25 ms
";
    let wanted = "\
E src/a.js:2:13 |JavaScript parse error: Unexpected token ';'
E src/index.js:2:1 |Module not found: Can't resolve './missing.js' in '/shop/src'
";
    assert_eq!(said("rspack", &files, rspack), wanted);

    let eslint = "\n$ROOT/src/a.js\n  3:5   error    'x' is not defined  no-undef\n  \
                  4:1   warning  Unexpected console statement  no-console\n\n\
                  ✖ 2 problems (1 error, 1 warning)\n";
    let wanted = "E src/a.js:3:5 no-undef|'x' is not defined\n\
                  W src/a.js:4:1 no-console|Unexpected console statement\n";
    assert_eq!(said("eslint", &["src/a.js"], eslint), wanted);
}

#[test]
fn reads_java_kotlin_and_scala_once_each() {
    let file = "src/main/java/shop/Till.java";
    let maven = "\
[ERROR] COMPILATION ERROR : 
[ERROR] $ROOT/src/main/java/shop/Till.java:[4,24] cannot find symbol
  symbol:   variable b
[ERROR] Failed to execute goal org.apache.maven.plugins:maven-compiler-plugin: Compilation failure
[ERROR] $ROOT/src/main/java/shop/Till.java:[4,24] cannot find symbol
[ERROR]   symbol:   variable b
[ERROR] [Help 1] http://cwiki.apache.org/confluence/display/MAVEN/MojoFailureException
";
    let wanted = "E src/main/java/shop/Till.java:4:24 |cannot find symbol\n";
    assert_eq!(said("maven", &[file], maven), wanted);

    let gradle = "\
> Task :compileJava FAILED
$ROOT/src/main/java/shop/Till.java:3: error: incompatible types: String cannot be converted to int
  int total() { return \"a\"; }
                       ^
* What went wrong:
Execution failed for task ':compileJava'.
  $ROOT/src/main/java/shop/Till.java:3: error: incompatible types: String cannot be converted to int
";
    let wanted = "E src/main/java/shop/Till.java:3:0 \
                  |incompatible types: String cannot be converted to int\n";
    assert_eq!(said("gradle", &[file], gradle), wanted);

    let kotlin = "e: file://$ROOT/Till.kt:3:24 Unresolved reference: b\n\
                  w: file://$ROOT/Till.kt:5:9 Variable 'x' is never used\n\
                  e: $ROOT/Till.kt: (7, 2): Expecting '}'\n";
    let wanted = "E Till.kt:3:24 |Unresolved reference: b\nE Till.kt:7:2 |Expecting '}'\n\
                  W Till.kt:5:9 |Variable 'x' is never used\n";
    // `file://C:/shop` has one slash more on Windows, and no such file is
    // made there: the engine is the same.
    if cfg!(unix) {
        assert_eq!(said("kotlin", &["Till.kt"], kotlin), wanted);
    }
    let sbt = "[error] $ROOT/Till.scala:3:24: not found: value b\n[error] one error found\n";
    let wanted = "E Till.scala:3:24 |not found: value b\n";
    assert_eq!(said("sbt", &["Till.scala"], sbt), wanted);
}

#[test]
fn reads_dotnet_swift_zig_and_dart() {
    let dotnet = "\
$ROOT/Program.cs(2,9): error CS0029: Cannot implicitly convert type 'string' to 'int' [$ROOT/net.csproj]
$ROOT/Program.cs(1,5): warning CS0219: The variable 'unused' is never used [$ROOT/net.csproj]

Build FAILED.

$ROOT/Program.cs(2,9): error CS0029: Cannot implicitly convert type 'string' to 'int' [$ROOT/net.csproj]
    1 Warning(s)
    1 Error(s)
";
    let wanted = "E Program.cs:2:9 CS0029|Cannot implicitly convert type 'string' to 'int'\n\
                  W Program.cs:1:5 CS0219|The variable 'unused' is never used\n";
    assert_eq!(said("net", &["Program.cs"], dotnet), wanted);

    let swift = "\
error: emit-module command failed with exit code 1 (use -v to see invocation)
$ROOT/Sources/Shop/main.swift:2:14: error: cannot find 'y' in scope
1 | let x: Int = \"a\"
2 | let unused = y
  |              `- error: cannot find 'y' in scope
";
    let wanted = "E Sources/Shop/main.swift:2:14 |cannot find 'y' in scope\n";
    assert_eq!(said("swift", &["Sources/Shop/main.swift"], swift), wanted);

    let zig = "src/main.zig:3:11: error: unused local constant\n    const x: i32 = \"a\";\n          ^\n\
               referenced by:\n    callMain [inlined]: /lib/std/start.zig:788:64\n";
    let wanted = "E src/main.zig:3:11 |unused local constant\n";
    assert_eq!(said("zig", &["src/main.zig"], zig), wanted);

    let dart = "bin/a.dart:3:9: Error: Undefined name 'y'.\n  print(y);\n        ^\n  \
                error - bin/a.dart:2:11 - A value can't be assigned. Try changing it. - invalid_assignment\n";
    let wanted = "E bin/a.dart:3:9 |Undefined name 'y'.\n\
                  E bin/a.dart:2:11 invalid_assignment|A value can't be assigned. Try changing it.\n";
    assert_eq!(said("dart", &["bin/a.dart"], dart), wanted);
}

/// What the checkers of today write, taken from a real run: Ruff, ty, Biome,
/// Oxlint, Stylelint and svelte-check.
#[test]
fn reads_the_checkers_of_today() {
    let files = [
        "src/a.py",
        "src/b.py",
        "src/a.js",
        "src/a.css",
        "src/A.svelte",
    ];
    let python = "\
F401 [*] `os` imported but unused
 --> src/a.py:1:8
  |
1 | import os
  |        ^^
help: Remove unused import: `os`

F821 Undefined name `b`
 --> src/a.py:6:7

invalid-syntax: Expected a parameter or the end of the parameter list
 --> src/b.py:1:7

Found 3 errors.
error[invalid-explicit-return]: Return type does not match returned value
 --> src/a.py:4:12
E501 is about a line that is too long
";
    let wanted = "\
E src/a.py:1:8 F401|`os` imported but unused
E src/a.py:6:7 F821|Undefined name `b`
E src/b.py:1:7 invalid-syntax|Expected a parameter or the end of the parameter list
E src/a.py:4:12 invalid-explicit-return|Return type does not match returned value
";
    assert_eq!(said("python today", &files, python), wanted);

    let web = "\
src/a.js:2:5 lint/suspicious/noAssignInExpressions ━━━━━━━━━━

  × The assignment should not be in an expression.

    1 │ let a = 1;
  i The use of assignments in expressions is confusing.

src/a.js:1:1 lint/style/useConst  FIXABLE  ━━━━━━━━━━

  ! This let declares a variable that is only assigned once.

src/a.js:2:14: warning eslint(no-debugger): `debugger` statement is not allowed
src/a.css
  1:5  ×  Unknown property \"colr\"  property-no-unknown

× 1 problem (1 error, 0 warnings)
1798600273053 START \"/shop\"
1798600273054 ERROR \"src/A.svelte\" 1:23 \"Type 'string' is not assignable to type 'number'.\"
1798600273054 COMPLETED 110 FILES 1 ERRORS 0 WARNINGS 1 FILES_WITH_PROBLEMS
";
    let wanted = "\
E src/a.js:2:5 lint/suspicious/noAssignInExpressions|The assignment should not be in an expression.
E src/a.css:1:5 property-no-unknown|Unknown property \"colr\"
E src/A.svelte:1:23 |Type 'string' is not assignable to type 'number'.
W src/a.js:1:1 lint/style/useConst|This let declares a variable that is only assigned once.
W src/a.js:2:14 |eslint(no-debugger): `debugger` statement is not allowed
";
    assert_eq!(said("web today", &files, web), wanted);
}

#[test]
fn reads_what_checks_the_languages_that_are_not_compiled() {
    let python = "*** Error compiling './a.py'...\n  File \"./a.py\", line 2\n    return a +\n\
                  \x20             ^\nSyntaxError: invalid syntax\n";
    let wanted = "E a.py:2:0 |SyntaxError: invalid syntax\n";
    assert_eq!(said("python", &["a.py"], python), wanted);
    let shell = "a.sh: line 3: syntax error: unexpected end of file\n";
    let wanted = "E a.sh:3:0 |syntax error: unexpected end of file\n";
    assert_eq!(said("shell", &["a.sh"], shell), wanted);
    let php = "PHP Parse error:  syntax error, unexpected token \";\" in a.php on line 2\n\
               Errors parsing a.php\n";
    let wanted = "E a.php:2:0 |syntax error, unexpected token \";\"\n";
    assert_eq!(said("php", &["a.php"], php), wanted);
    let ruby = "ruby: a.rb:3: syntax error, unexpected `end' (SyntaxError)\nend end\n^~~\n";
    let wanted = "E a.rb:3:0 |syntax error, unexpected `end' (SyntaxError)\n";
    assert_eq!(said("ruby", &["a.rb"], ruby), wanted);

    let elixir = "\
Compiling 1 file (.ex)
warning: variable \"b\" is unused
  lib/shop.ex:3: Shop.total/1


== Compilation error in file lib/shop.ex ==
** (CompileError) lib/shop.ex:4: undefined function c/0
";
    let wanted = "E lib/shop.ex:4:0 CompileError|undefined function c/0\n\
                  W lib/shop.ex:3:0 |variable \"b\" is unused\n";
    assert_eq!(said("elixir", &["lib/shop.ex"], elixir), wanted);
    let newer = "    error: undefined variable \"c\"\n    │\n  4 │     a + c\n    │         ^\n    │\n    \
                 └─ lib/shop.ex:4:9: Shop.total/1\n";
    let wanted = "E lib/shop.ex:4:9 |undefined variable \"c\"\n";
    assert_eq!(said("elixir2", &["lib/shop.ex"], newer), wanted);
}

/// What a program says while it is built is no problem of its own.
#[test]
fn ordinary_lines_say_nothing_is_wrong() {
    let output = "\
[1/2] Building C object CMakeFiles/shop.dir/src/main.c.o
   Compiling shop v0.1.0 ($ROOT)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.4s
Listening on http://127.0.0.1:8080
12:30:05 all is well
0 errors, 0 warnings
copy src/main.c:ro
";
    assert_eq!(said("quiet", &["src/main.c"], output), "");
}

/// A project inside the project, whose tool speaks from its own folder, and a
/// file that is not of the project: it is shown, and leads nowhere.
#[test]
fn a_place_is_found_from_where_the_tool_ran() {
    let root = project("inside", &["api/src/main.rs", "Cargo.toml"]);
    let folder = root.join("api");
    let output = "error: one\n --> src/main.rs:2:5\nerror: two\n --> api/src/main.rs:3:5\n\
                  error: three\n --> /elsewhere/lib.rs:4:5\nerror: four\n --> ../../secret.rs:5:1\n";
    let problems = read(output, &folder, &root);
    let files: Vec<_> = problems.iter().map(|p| p.file.as_str()).collect();
    let wanted = [
        "api/src/main.rs",
        "api/src/main.rs",
        "/elsewhere/lib.rs",
        "../../secret.rs",
    ];
    assert_eq!(files, wanted);
    let there: Vec<_> = problems.iter().map(|p| p.path(&root).is_some()).collect();
    assert_eq!(there, [true, true, false, false]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_build_that_says_no_place_keeps_its_last_lines() {
    let root = project("tail", &[]);
    let mut reader = Reader::default();
    (0..100).for_each(|i| reader.line(&format!("step {i}")));
    assert_eq!(reader.last_lines().last(), Some("step 99"));
    let (problems, more, tail) = reader.finish(&root, &root, false);
    assert!(problems.is_empty() && more == 0);
    assert!(
        tail.starts_with("step 70\n") && tail.ends_with("step 99"),
        "{tail}"
    );
    let mut reader = Reader::default();
    reader.line("done");
    assert_eq!(reader.finish(&root, &root, true).2, "");
}

/// The errors have their place even after hundreds of warnings.
#[test]
fn hundreds_of_problems_are_counted_and_the_errors_come_first() {
    let root = project("many", &["a.c"]);
    let mut text = String::new();
    for i in 1..=300 {
        let _ = writeln!(text, "a.c:{i}:1: warning: unused");
    }
    text += "a.c:1:1: error: wrong\n";
    let mut reader = Reader::default();
    text.lines().for_each(|line| reader.line(line));
    assert_eq!(reader.errors(), 1);
    let (problems, more, _) = reader.finish(&root, &root, false);
    assert_eq!((problems.len(), more), (201, 100));
    assert_eq!(problems[0].message, "wrong");
    let _ = std::fs::remove_dir_all(root);
}

fn one(message: &str, line: usize) -> Problem {
    Problem {
        weight: Weight::Error,
        code: String::new(),
        message: message.to_owned(),
        file: "a.c".to_owned(),
        line,
        column: 1,
    }
}

fn build(title: &str, took: u64, problems: Vec<Problem>) -> Build {
    Build {
        at: 1,
        title: title.to_owned(),
        command: "make".to_owned(),
        took,
        exit: Some(i32::from(!problems.is_empty())),
        problems,
        ..Build::default()
    }
}

/// An error whose line moved is the same one; the same twice are two.
#[test]
fn a_build_is_compared_with_the_one_before_of_the_same_task() {
    let builds = [
        build("make", 1000, vec![one("a", 3), one("b", 9), one("b", 12)]),
        build("make docs", 9, Vec::new()),
        build("make", 1500, vec![one("a", 5), one("c", 1), one("b", 9)]),
        build("make", 1200, Vec::new()),
    ];
    assert_eq!(change(&builds, 0), None);
    assert_eq!(change(&builds, 1), None);
    let now = change(&builds, 2).unwrap();
    assert_eq!((now.took, now.was_ok, now.gone), (1000, false, 1));
    assert_eq!(now.new, [1]);
    let last = change(&builds, 3).unwrap();
    assert_eq!((last.gone, last.new.len()), (3, 0));
    assert!(builds[3].ok() && change(&builds, 4).is_none());
}

#[test]
fn the_builds_are_kept_without_their_secrets() {
    let dir = project("kept", &[]);
    std::fs::create_dir_all(&dir).unwrap();
    let history = History {
        file: dir.join("shop.jsonl"),
    };
    assert!(history.read().unwrap().is_empty());
    let key = format!("ghp_{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5");
    let asked = Asked {
        title: "make: all".to_owned(),
        command: "make".to_owned(),
        root: dir.clone(),
        folder: dir.clone(),
    };
    let said = format!("a.c:3:1: error: bad key {key}\n");
    let built = asked.read(&said, Some(1), Duration::from_millis(10));
    history.add(&built).unwrap();
    let text = std::fs::read_to_string(dir.join("shop.jsonl")).unwrap();
    assert!(!text.contains(&key) && text.contains("bad key"), "{text}");
    // A line of a newer VYRON stays.
    std::fs::write(dir.join("shop.jsonl"), text + "{\"new\": 1}\n").unwrap();
    for i in 0..MOST_BUILDS as u64 {
        history.add(&build("make", i, Vec::new())).unwrap();
    }
    let builds = history.read().unwrap();
    assert_eq!((builds.len(), builds[0].took), (MOST_BUILDS, 0));
    let text = std::fs::read_to_string(dir.join("shop.jsonl")).unwrap();
    assert!(text.contains("{\"new\": 1}"));
    history.clear().unwrap();
    history.clear().unwrap();
    assert!(history.read().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
