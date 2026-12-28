//! The reports, the lines and the commands of the tools of tests, as the real
//! ones write them (`tests/real_tools.rs` runs those that are here).

use super::*;

/// A project in a new folder, that goes with it.
struct Shop(PathBuf);

impl Shop {
    fn with(files: &[(&str, &str)]) -> Shop {
        let id = TaskId::random().unwrap();
        let folder = std::env::temp_dir().join(format!("vyron-tried-{id}"));
        std::fs::create_dir_all(&folder).unwrap();
        let shop = Shop(folder);
        files.iter().for_each(|(file, text)| shop.write(file, text));
        shop
    }

    fn write(&self, file: &str, text: &str) {
        let file = self.0.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How each test ended, as `+ suite | name | why`.
fn told(results: &[TestResult]) -> Vec<String> {
    let one = |r: &TestResult| {
        let mark = match r.outcome {
            Outcome::Passed => '+',
            Outcome::Failed => '!',
            Outcome::Skipped => '-',
        };
        let why = r.message.replace('\n', " / ");
        format!("{mark} {} | {} | {why}", r.suite, r.name)
            .trim_end()
            .to_owned()
    };
    results.iter().map(one).collect()
}

fn read(report: &str) -> Vec<String> {
    told(&reports::read(report, Path::new("/home/nora/shop")))
}

#[test]
fn reads_the_report_of_junit_whoever_wrote_it() {
    // Maven and Gradle.
    let java = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="shop.CartTest" tests="4" skipped="1" failures="1" errors="1" time="0.045">
  <properties><property name="java.version" value="21"/></properties>
  <testcase name="breaks()" classname="shop.CartTest" time="1,234.016">
    <failure message="expected: &lt;a &amp; b&gt;" type="Failed">Failed: expected: &lt;a &amp; b&gt;
	at app//shop.CartTest.breaks(CartTest.java:12)
</failure><system-out><![CDATA[a <b> it printed]]></system-out>
  </testcase>
  <testcase name="adds()" classname="shop.CartTest" time="0.001"/>
  <testcase name="stops()" classname="shop.CartTest"><error message="no &#x65;nd"/></testcase>
  <testcase name="later()" classname="shop.CartTest" time="0.0"><skipped/></testcase>
</testsuite>"#;
    assert_eq!(
        read(java),
        [
            "! shop.CartTest | breaks() | Failed: expected: <a & b> / \t\
             at app//shop.CartTest.breaks(CartTest.java:12)",
            "+ shop.CartTest | adds() |",
            "! shop.CartTest | stops() | no end",
            "- shop.CartTest | later() |",
        ]
    );
    let all = reports::read(java, Path::new("/home/nora/shop"));
    assert_eq!(
        (all[0].ms, all[1].ms, all[2].ms),
        (Some(1_234_016), Some(1), None)
    );

    // CTest: why it failed is in what it printed, and it has no suite.
    let ctest = r#"<testsuite name="(empty)" tests="3" failures="1" disabled="1">
	<testcase name="adds" classname="adds" time="0.003" status="run">
		<system-out>fine</system-out></testcase>
	<testcase name="it breaks" classname="it breaks" time="0.001" status="fail">
		<failure message="Failed"/><properties/>
		<system-out>/home/nora/shop/t.cpp:4: 3 != 4
</system-out></testcase>
	<testcase name="later" classname="later" time="0" status="disabled">
		<system-out>Disabled</system-out></testcase>
</testsuite>"#;
    assert_eq!(
        read(ctest),
        [
            "+  | adds |",
            "!  | it breaks | Failed / /home/nora/shop/t.cpp:4: 3 != 4",
            "-  | later |",
        ]
    );

    // PHPUnit, whose class has a name of PHP and another one.
    let php = r#"<testsuites><testsuite name="/home/nora/shop/phpunit.xml">
<testsuite name="Shop\CartTest"><testcase name="testBreaks"
 file="/home/nora/shop/tests/CartTest.php" line="7" class="Shop\CartTest"
 classname="Shop.CartTest" time="0.0004"><failure type="E">Shop\CartTest::testBreaks
/home/nora/shop/tests/CartTest.php:8</failure></testcase></testsuite></testsuite></testsuites>"#;
    assert_eq!(
        read(php),
        [
            r"! Shop\CartTest | testBreaks | Shop\CartTest::testBreaks / /home/nora/shop/tests/CartTest.php:8"
        ]
    );

    // Node: every class is `test`, the groups are around.
    let node = r#"<testsuites><testcase name="adds" time="0.0006" classname="test"/>
<testsuite name="cart"><testsuite name="empty"><testcase name="breaks" classname="test">
<failure message="4 == 3">4 == 3</failure></testcase></testsuite></testsuite></testsuites>"#;
    assert_eq!(
        read(node),
        ["+  | adds |", "!  | cart empty breaks | 4 == 3"]
    );

    // Mocha and Bun say the file.
    let mocha = r#"<testsuite name="Mocha Tests" tests="2">
<testcase classname="" name="adds" file="/home/nora/shop/test/cart.js" time="0"/>
<testcase classname="cart" name="breaks" file="/home/nora/shop/test/cart.js" time="0"
><failure>3 == 4</failure></testcase></testsuite>"#;
    assert_eq!(
        read(mocha),
        [
            "+ test/cart.js | adds |",
            "! test/cart.js | cart breaks | 3 == 4"
        ]
    );
    // Bun says the groups from the last one to the first.
    let bun = r#"<testsuites name="bun test"><testsuite name="a.test.ts" file="a.test.ts">
<testsuite name="cart" file="a.test.ts"><testsuite name="empty" file="a.test.ts">
<testcase name="adds" classname="empty &gt; cart" file="a.test.ts" time="0."/>
</testsuite></testsuite></testsuite></testsuites>"#;
    assert_eq!(read(bun), ["+ a.test.ts | cart empty adds |"]);
}

#[test]
fn reads_the_reports_of_dotnet_rspec_and_dart() {
    let trx = "\u{feff}<?xml version=\"1.0\"?>\r\n\
<TestRun xmlns=\"http://microsoft.com/schemas/VisualStudio/TeamTest/2010\"><Results>\r\n\
<UnitTestResult testId=\"a1\" testName=\"Shop.CartTest.Each(n: 2.5)\" duration=\"00:01:00.0045\" outcome=\"Failed\">\
<Output><StdOut>said</StdOut><ErrorInfo><Message>Expected: 1</Message>\
<StackTrace>   at Shop.CartTest.Each(Int32 n) in /home/nora/shop/CartTest.cs:line 8</StackTrace>\
</ErrorInfo></Output></UnitTestResult>\
<UnitTestResult testId=\"a2\" testName=\"adds two\" outcome=\"Passed\" duration=\"00:00:00.0021\"/>\
<UnitTestResult testId=\"a3\" testName=\"Shop.Old.Later\" outcome=\"NotExecuted\"/></Results>\
<TestDefinitions><UnitTest id=\"a2\" name=\"adds two\"><Execution id=\"x\"/>\
<TestMethod className=\"Shop.CartTest, Shop, Version=1.0\" name=\"Adds\"/></UnitTest></TestDefinitions></TestRun>";
    assert_eq!(
        read(trx),
        [
            "! Shop.CartTest | Each(n: 2.5) | Expected: 1 /    \
             at Shop.CartTest.Each(Int32 n) in /home/nora/shop/CartTest.cs:8",
            "+ Shop.CartTest | adds two |",
            "- Shop.Old | Later |",
        ]
    );
    assert_eq!(reports::read(trx, Path::new("/"))[0].ms, Some(60_005));

    let rspec = r#"{"version":"3.13.7","examples":[
{"full_description":"Cart adds","status":"passed","file_path":"./spec/cart_spec.rb","run_time":0.0021},
{"full_description":"Cart breaks","status":"failed","file_path":"./spec/cart_spec.rb",
"exception":{"message":"\nexpected: 4\n     got: 3\n","backtrace":["./spec/cart_spec.rb:4:in `x'"]}},
{"full_description":"Cart later","status":"pending","file_path":"./spec/cart_spec.rb"}]}"#;
    assert_eq!(
        read(rspec),
        [
            "+ spec/cart_spec.rb | Cart adds |",
            "! spec/cart_spec.rb | Cart breaks | expected: 4 /      got: 3 / ./spec/cart_spec.rb:4:in `x'",
            "- spec/cart_spec.rb | Cart later |",
        ]
    );

    let dart = r#"{"protocolVersion":"0.1.2","type":"start","time":0}
{"suite":{"id":0,"path":"/home/nora/shop/test/cart_test.dart"},"type":"suite","time":0}
{"test":{"id":1,"name":"loading test/cart_test.dart","suiteID":0},"type":"testStart","time":1}
{"testID":1,"result":"success","skipped":false,"hidden":true,"type":"testDone","time":886}
{"test":{"id":3,"name":"adds","suiteID":0},"type":"testStart","time":888}
{"testID":3,"result":"success","skipped":false,"hidden":false,"type":"testDone","time":897}
{"test":{"id":5,"name":"cart breaks","suiteID":0},"type":"testStart","time":898}
{"testID":5,"error":"Expected: <4>\n  Actual: <3>\n","stackTrace":"test/cart_test.dart 6:7  main\n","type":"error"}
{"testID":5,"result":"failure","skipped":false,"hidden":false,"type":"testDone","time":908}
{"test":{"id":6,"name":"cart later","suiteID":0},"type":"testStart","time":908}
{"testID":6,"result":"success","skipped":true,"hidden":false,"type":"testDone","time":909}"#;
    assert_eq!(
        read(dart),
        [
            "+ test/cart_test.dart | adds |",
            "! test/cart_test.dart | cart breaks | \
             Expected: <4> /   Actual: <3> / test/cart_test.dart:6:7  main",
            "- test/cart_test.dart | cart later |",
        ]
    );
}

#[test]
fn a_report_that_is_none_or_is_cut_does_no_harm() {
    // One cut short, by tests that were killed: those before are told.
    let cut = r#"<testsuite name="shop"><testcase name="adds" classname="Cart"/>
<testcase name="breaks" classname="Cart"><failure message="4 "#;
    assert_eq!(read(cut), ["+ Cart | adds |"]);
    // Another sort of XML, or of JSON, and an entity that is never followed.
    for other in [
        "",
        "<project><testcase name=\"no\"/></project>",
        "{\"examples\": 3}",
        "[1]",
        "words",
    ] {
        assert_eq!(read(other), [""; 0], "{other}");
    }
    let named = r#"<!DOCTYPE t [<!ENTITY f SYSTEM "file:///etc/passwd">]>
<testsuite><testcase name="a"><failure>[&f;&amp;]</failure></testcase></testsuite>"#;
    assert_eq!(read(named), ["!  | a | [&]"]);
}

/// What a tool writes, read line by line.
fn heard(command: &str, root: &Path, said: &str) -> Vec<String> {
    let mut reader = Reader::of(command, root);
    said.lines().for_each(|line| reader.line(line));
    told(&reader.finish().0)
}

#[test]
fn reads_the_tools_that_name_their_tests_as_they_run() {
    let nowhere = Path::new("nowhere");
    let swift = "Test Suite 'CartTests' started at 2026-12-28 03:12:48.745
Test Case 'CartTests.testAdds' started at 2026-12-28 03:12:48.745
Test Case 'CartTests.testAdds' passed (0.001 seconds)
Test Case '-[ShopTests.CartTests testBreaks]' started.
/home/nora/shop/Tests/CartTests.swift:8: error: CartTests.testBreaks : not equal
Test Case '-[ShopTests.CartTests testBreaks]' failed (0.0 seconds).
\t Executed 2 tests, with 1 failure";
    assert_eq!(
        heard(
            "swift test --xunit-output {reports}/swift.xml",
            nowhere,
            swift
        ),
        [
            "+ CartTests | testAdds |",
            "! CartTests | testBreaks | \
             /home/nora/shop/Tests/CartTests.swift:8: error: CartTests.testBreaks : not equal",
        ]
    );
    let minitest = "Run options: -v --seed 35257

CartTest#test_breaks = 0.02 s = F
CartTest#test_it's later = 0.00 s = S
CartTest#test_adds = 0.00 s = .

  1) Failure:
CartTest#test_breaks [/home/nora/shop/test/cart_test.rb:5]:
Expected: 4
  Actual: 3

  2) Skipped:
CartTest#test_it's later [/home/nora/shop/test/cart_test.rb:7]:
later

3 runs, 2 assertions, 1 failures, 0 errors, 1 skips";
    assert_eq!(
        heard("bundle exec rake test TESTOPTS=-v", nowhere, minitest),
        [
            "! CartTest | test_breaks | \
             /home/nora/shop/test/cart_test.rb:5 / Expected: 4 /   Actual: 3",
            "- CartTest | test_it's later |",
            "+ CartTest | test_adds |",
        ]
    );
    let exunit = "Compiling 1 file (.ex)

ShopTest [test/shop_test.exs]
  * test cart later [L#14]  * test cart later (skipped) [L#14]
  * test adds [L#4]  * test adds (0.00ms) [L#4]
  * test other (excluded) [L#4]
  * test cart breaks [L#9]  * test cart breaks (2.7ms) [L#9]

  1) test cart breaks (ShopTest)
     test/shop_test.exs:9
     Assertion with == failed

Finished in 0.01 seconds (0.00s async, 0.01s sync)
3 tests, 1 failure, 1 skipped";
    let breaks = "! test/shop_test.exs | test cart breaks | \
                  test/shop_test.exs:9 / Assertion with == failed";
    assert_eq!(
        heard("mix test --trace", nowhere, exunit),
        [
            "- test/shop_test.exs | test cart later |",
            "+ test/shop_test.exs | test adds |",
            breaks
        ]
    );
    // In an umbrella, from the folder of the application.
    let shop = Shop::with(&[("apps/till/test/shop_test.exs", "")]);
    assert_eq!(
        heard("mix test --trace", &shop.0, &format!("==> till\n{exunit}"))[2],
        breaks.replace("test/shop_test.exs", "apps/till/test/shop_test.exs")
    );
    let zig = "error: 'root.test.breaks' failed:
       expected 4, found 3
       /home/nora/shop/src/root.zig:21:5: 0x124eef1 in test.breaks (root.zig)
failed command: ./.zig-cache/o/test --listen=-

Build Summary: 3/5 steps succeeded (1 failed); 3/5 tests passed (1 skipped, 1 failed)";
    assert_eq!(
        heard("zig build test --summary all", nowhere, zig),
        ["! root | breaks | expected 4, found 3 / \
          /home/nora/shop/src/root.zig:21:5: 0x124eef1 in test.breaks (root.zig)"]
    );
    // All of them pass: only the step has a name.
    let zig = "Build Summary: 5/5 steps succeeded; 5/5 tests passed";
    assert_eq!(
        heard("zig build test --summary all", nowhere, zig),
        ["+ build.zig | test |"]
    );
}

#[test]
fn reads_what_any_tool_writes_as_tap() {
    let tap = "TAP version 13
# Subtest: cart
    # Subtest: adds
    ok 1 - adds
      ---
      duration_ms: 12.6
      ...
    not ok 2 - breaks
      ---
      at: 'test/cart.js:3:1'
      ...
    1..2
not ok 1 - cart
ok 2 - later # SKIP no till
not ok 3 - someday # TODO
ok
1..4";
    assert_eq!(
        heard("prove -v", Path::new("nowhere"), tap),
        [
            "+  | cart adds |",
            "!  | cart breaks | at: 'test/cart.js:3:1'",
            "-  | later |",
            "-  | someday |",
            "+  | 5 |",
        ]
    );
    // What a test of Cargo prints is not its result.
    let said = "TAP version 13\nok 1 - adds\ntest tests::adds ... ok";
    assert_eq!(
        heard("cargo test", Path::new("nowhere"), said),
        ["+  | tests::adds |"]
    );
}

/// Runs a command that writes these lines in a file.
fn writes(file: &str, text: &str) -> String {
    let sign = |line: &str| line.replace('<', "^<").replace('>', "^>");
    let lines = text.lines().map(|line| match cfg!(windows) {
        true => format!("echo {}>> {file}", sign(line)),
        false => format!("echo '{line}' >> {file}"),
    });
    lines.collect::<Vec<_>>().join(" && ")
}

fn runs(root: &Path, command: &str) -> Run {
    run(
        root,
        command,
        None,
        &|| true,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

const TWO: &str = "<testsuite><testcase name=\"adds\" classname=\"shop.CartTest\"/>
<testcase name=\"breaks\" classname=\"shop.CartTest\"><failure>at shop.CartTest.breaks(CartTest.java:12)
</failure></testcase></testsuite>";

#[test]
fn a_run_reads_the_reports_it_asked_for_and_leaves_none() {
    let shop = Shop::with(&[("src/test/java/shop/CartTest.java", "")]);
    let temp = shop.0.join("a temp");
    std::fs::create_dir_all(&temp).unwrap();
    let within = Within {
        temp: Some(temp.clone()),
        ..Within::default()
    };
    let command = writes("{reports}/junit.xml", TWO);
    let stop = AtomicBool::new(false);
    let (run, _) = run_within(within, &shop.0, &command, &|| true, &stop, &mut |_| {});
    let place = "src/test/java/shop/CartTest.java";
    assert_eq!(
        told(&run.results),
        [
            "+ shop.CartTest | adds |".to_owned(),
            format!("! shop.CartTest | breaks | at shop.CartTest.breaks({place}:12)"),
        ],
        "{}",
        run.tail
    );
    assert_eq!(
        places(&run.results[1].message, &shop.0),
        [(PathBuf::from(place), 12)]
    );
    assert_eq!(
        std::fs::read_dir(&temp).unwrap().count(),
        0,
        "nothing is left"
    );
    // It is kept as it was asked: the folder is another one each time.
    assert_eq!(run.command, command);
}

#[test]
fn a_run_reads_the_reports_left_in_the_project_by_it_alone() {
    let old = "<testsuite><testcase name=\"old\" classname=\"shop.Old\"/></testsuite>";
    let shop = Shop::with(&[
        ("target/surefire-reports/TEST-shop.Old.xml", old),
        ("node_modules/x/test-results/junit.xml", old),
    ]);
    let run = runs(
        &shop.0,
        &writes("target/surefire-reports/TEST-shop.CartTest.xml", TWO),
    );
    let names: Vec<&str> = run.results.iter().map(|r| &*r.name).collect();
    assert_eq!(names, ["adds", "breaks"], "{}", run.tail);
    // Nothing new: the end of what was said, not what another run told.
    let run = runs(&shop.0, "echo nothing");
    assert_eq!((run.results.len(), run.tail.trim()), (0, "nothing"));
}

#[test]
fn a_report_where_all_passes_does_not_hide_that_the_rest_went_wrong() {
    let shop = Shop::with(&[]);
    let one = "<testsuite><testcase name=\"adds\" classname=\"A\"/></testsuite>";
    let command = format!(
        "{} && echo no such module&& exit 3",
        writes("{reports}/a.xml", one)
    );
    let run = runs(&shop.0, &command);
    assert_eq!((run.results.len(), run.exit), (1, Some(3)));
    assert!(run.tail.contains("no such module"), "{}", run.tail);
    let run = runs(&shop.0, &writes("{reports}/a.xml", one));
    assert_eq!((run.results.len(), &*run.tail), (1, ""));
}

#[test]
fn the_tests_of_a_place_with_spaces_say_where_they_failed() {
    let shop = Shop::with(&[("nora's shop/t.cpp", "")]);
    let root = shop.0.join("nora's shop");
    let said = format!(
        "{}{}t.cpp:4: 3 != 4",
        root.display(),
        std::path::MAIN_SEPARATOR
    );
    assert_eq!(places(&said, &root), [(PathBuf::from("t.cpp"), 4)]);
}

#[test]
fn suggests_the_tests_of_every_language() {
    let gradle = if cfg!(windows) {
        ".\\gradlew.bat"
    } else {
        "sh ./gradlew"
    };
    let package = |test: &str| format!(r#"{{"scripts": {{"test": "{test}"}}}}"#);
    let (node, bun) = (package("node --test test/*.js"), package("bun test"));
    let cases: &[(&[(&str, &str)], &str)] = &[
        (
            &[("CMakeLists.txt", "enable_testing()")],
            "cmake -S . -B build && cmake --build build && ctest --test-dir build \
             --output-on-failure -C Debug --output-junit {reports}/ctest.xml",
        ),
        (&[("CMakeLists.txt", "project(shop)")], ""),
        (
            &[
                ("pom.xml", ""),
                ("cart/src/test/java/shop/CartTest.java", ""),
            ],
            "mvn test -fae",
        ),
        (&[("pom.xml", ""), ("src/main/java/shop/Cart.java", "")], ""),
        (
            &[
                ("build.gradle.kts", ""),
                ("gradlew", ""),
                ("gradlew.bat", ""),
                ("src/test/kotlin/CartTest.kt", ""),
            ],
            &format!("{gradle} cleanTest test --continue"),
        ),
        (
            &[
                ("shop.sln", ""),
                (
                    "tests/Shop.Tests/Shop.Tests.csproj",
                    "Microsoft.NET.Test.Sdk",
                ),
            ],
            "dotnet test --logger trx --results-directory {reports}",
        ),
        (&[("shop.csproj", "<OutputType>Exe")], ""),
        (
            &[
                (
                    "composer.json",
                    r#"{"scripts": {"test": "phpunit --colors"}}"#,
                ),
                ("phpunit.xml", ""),
            ],
            "php vendor/bin/phpunit --log-junit {reports}/phpunit.xml",
        ),
        (
            &[("composer.json", "{}"), ("artisan", "")],
            "php artisan test --log-junit {reports}/phpunit.xml",
        ),
        (
            &[("Gemfile", ""), ("spec/cart_spec.rb", "")],
            "bundle exec rspec --format progress --format json --out {reports}/rspec.json",
        ),
        (
            &[("Rakefile", ""), ("test/cart_test.rb", "")],
            "rake test TESTOPTS=-v",
        ),
        (
            &[
                ("Gemfile", ""),
                ("bin/rails", ""),
                ("test/cart_test.rb", ""),
            ],
            "bundle exec rails test -v",
        ),
        (
            &[("Package.swift", ""), ("Tests/CartTests.swift", "")],
            "swift test --xunit-output {reports}/swift.xml",
        ),
        (
            &[("pubspec.yaml", ""), ("test/cart_test.dart", "")],
            "dart test --file-reporter=json:{reports}/dart.json",
        ),
        (
            &[("mix.exs", ""), ("test/cart_test.exs", "")],
            "mix test --trace",
        ),
        (
            &[("build.zig", "b.step(\"test\", \"Run them\")")],
            "zig build test --summary all",
        ),
        (
            &[("package.json", r#"{"devDependencies": {"mocha": "12"}}"#)],
            "npx mocha --reporter xunit --reporter-option output={reports}/mocha.xml",
        ),
        (
            &[("package.json", &node)],
            "node --test --test-reporter=junit \
             --test-reporter-destination={reports}/node.xml test/*.js",
        ),
        (
            &[("package.json", &bun)],
            "bun test --reporter=junit --reporter-outfile={reports}/bun.xml",
        ),
        (
            &[(
                "package.json",
                r#"{"devDependencies": {"@playwright/test": "1"}}"#,
            )],
            "npx playwright test --reporter=list,junit",
        ),
    ];
    for (files, command) in cases {
        let shop = Shop::with(files);
        let found = suggest(&shop.0).into_iter().next().map(|s| s.command);
        assert_eq!(found.unwrap_or_default(), *command, "{files:?}");
    }
    // The tests of the pages come after those of the code.
    let both = r#"{"devDependencies": {"jest": "1", "@playwright/test": "1"}}"#;
    let shop = Shop::with(&[("package.json", both)]);
    let found: Vec<String> = suggest(&shop.0).into_iter().map(|s| s.command).collect();
    let pages = "npx playwright test --reporter=list,junit";
    let jest = "npx jest --json --outputFile={json}";
    assert_eq!(found, [jest, pages]);
    for (file, text, command) in [
        ("test/a.js", "test('a')", jest),
        ("test/b.js", "from '@playwright/test'", pages),
    ] {
        std::fs::create_dir_all(shop.0.join("test")).unwrap();
        std::fs::write(shop.0.join(file), text).unwrap();
        let found = for_file(&shop.0, Path::new(file), &|_| true).unwrap();
        assert_eq!(found.command, command, "{file}");
    }
}

/// What the person or a model reads has no option of ours.
#[test]
fn a_command_to_read_asks_for_no_report() {
    for (command, shown) in [
        (
            "ctest --test-dir build -C Debug --output-junit {reports}/ctest.xml -R '^(a)$'",
            "ctest --test-dir build -C Debug -R '^(a)$'",
        ),
        (
            "dotnet test --logger trx --results-directory {reports}",
            "dotnet test",
        ),
        (
            "php vendor/bin/phpunit --log-junit {reports}/phpunit.xml",
            "php vendor/bin/phpunit",
        ),
        (
            "bundle exec rspec --format progress --format json --out {reports}/rspec.json -e a",
            "bundle exec rspec -e a",
        ),
        (
            "swift test --xunit-output {reports}/swift.xml",
            "swift test",
        ),
        (
            "dart test --file-reporter=json:{reports}/dart.json",
            "dart test",
        ),
        (
            "npx mocha --reporter xunit --reporter-option output={reports}/mocha.xml",
            "npx mocha",
        ),
        (
            "node --test --test-reporter=junit --test-reporter-destination={reports}/node.xml",
            "node --test",
        ),
        (
            "bun test --reporter=junit --reporter-outfile={reports}/bun.xml",
            "bun test",
        ),
        ("npx jest --json --outputFile={json} -t a", "npx jest -t a"),
        ("mvn test -fae", "mvn test -fae"),
    ] {
        assert_eq!(to_read(command), shown);
    }
}

#[test]
fn runs_some_tests_again_with_every_tool() {
    let shop = Shop::with(&[
        ("tests/test_cart.py", ""),
        ("test/cart.test.js", ""),
        ("test/cart.bats", ""),
        ("tests/cart.ry", ""),
        ("spec/cart_spec.rb", ""),
        ("test/cart_test.dart", ""),
        ("cart/src/test/java/shop/CartTest.java", ""),
        ("till/src/test/kotlin/shop/TillTest.kt", ""),
    ]);
    let python = "tests/test_cart.py";
    let js = "test/cart.test.js";
    let q = quote;
    let cases: Vec<(&str, Vec<Named>, String)> = vec![
        (
            "cargo test --workspace --no-fail-fast",
            vec![("shop", "tests::adds"), ("shop", "tests::breaks")],
            "cargo test --workspace --no-fail-fast -- --exact tests::adds tests::breaks".into(),
        ),
        (
            "cargo test -- --test-threads=1",
            vec![("shop (doc)", "src/lib.rs - add (2)")],
            format!("cargo test -- --test-threads=1 {}", q("src/lib.rs - add")),
        ),
        (
            ".venv/bin/python -m pytest -v tests -k cart",
            vec![(python, "Cart::test_a[x y]")],
            format!(
                ".venv/bin/python -m pytest -v -k cart {}",
                q("tests/test_cart.py::Cart::test_a[x y]")
            ),
        ),
        (
            "python3 -m unittest discover -v -s tests",
            vec![(python, "Cart::test_a")],
            format!(
                "python3 -m unittest discover -v -s tests -k {}",
                q("*test_cart.Cart.test_a")
            ),
        ),
        (
            "go test -v ./...",
            vec![("example.com/shop", "TestA/one_two")],
            format!(
                "go test -count=1 -run {} -v example.com/shop",
                q("^TestA$/^one_two$")
            ),
        ),
        (
            "go test -v ./...",
            vec![
                ("example.com/shop", "TestA/one"),
                ("example.com/till", "TestB"),
            ],
            format!(
                "go test -count=1 -run {} -v example.com/shop example.com/till",
                q("^(TestA|TestB)$")
            ),
        ),
        (
            "rythme test",
            vec![("tests/cart.ry", "adds two")],
            format!("rythme test --filter {} tests/cart.ry", q("adds two")),
        ),
        (
            "rythme test",
            vec![("tests/cart.ry", "a"), ("tests/cart.ry", "b")],
            "rythme test tests/cart.ry".into(),
        ),
        (
            "facile test",
            vec![("tests/cart.ry", "adds two")],
            format!("facile test --filter {}", q("adds two")),
        ),
        (
            "bats --timing -r test",
            vec![("test/cart.bats", "a (b)"), ("test/cart.bats", "c")],
            format!(
                "bats --timing --filter {} test/cart.bats",
                q(r"^(a \(b\)|c)$")
            ),
        ),
        (
            "npx jest --json --outputFile={json}",
            vec![(js, "cart adds")],
            format!(
                "npx jest --json --outputFile={{json}} -t {} --runTestsByPath {js}",
                q("^(cart adds)$")
            ),
        ),
        (
            "npx vitest run --reporter=json --outputFile={json}",
            vec![(js, "cart adds")],
            format!(
                "npx vitest run --reporter=json --outputFile={{json}} {js} -t {}",
                q(r"^\s*(cart( > | )adds)$")
            ),
        ),
        (
            "npx mocha --reporter xunit",
            vec![(js, "it's \"a\"")],
            format!("npx mocha --reporter xunit --grep {}", q("^(it.s .a.)$")),
        ),
        (
            "npx playwright test --reporter=list,junit",
            vec![
                ("cart.spec.js", "cart it's a (b)"),
                ("cart.spec.js", "c (2)"),
            ],
            format!(
                "npx playwright test --reporter=list,junit --grep {}",
                q(r"(^| )(cart\.spec\.js c( \(2\))?|cart\.spec\.js cart it.s a \(b\))( @.*)?$")
            ),
        ),
        (
            "npx playwright test",
            vec![(js, "cart adds")],
            format!(
                "npx playwright test {} --grep {}",
                q(r"test.cart\.test\.js"),
                q(r"(^| )((test/)?cart\.test\.js cart adds)( @.*)?$")
            ),
        ),
        (
            "node --test",
            vec![("", "cart adds")],
            format!("node --test --test-name-pattern={}", q("^(cart adds)$")),
        ),
        (
            "bun test",
            vec![(js, "cart adds")],
            format!("bun test ./{js} -t {}", q("^(cart adds)$")),
        ),
        (
            "./mvnw test -fae",
            vec![
                ("shop.CartTest", "adds"),
                ("shop.CartTest", "each(int)[2]"),
                ("shop.Till", "it works"),
            ],
            format!(
                "./mvnw test -fae {} -Dsurefire.failIfNoSpecifiedTests=false",
                q("-Dtest=shop.CartTest#adds+each,shop.Till")
            ),
        ),
        (
            "sh ./gradlew cleanTest test --continue",
            vec![("shop.CartTest", "adds()"), ("shop.CartTest", "[2] 2")],
            "sh ./gradlew cleanTest test --tests shop.CartTest --continue".into(),
        ),
        (
            "dotnet test --logger trx",
            vec![("Shop.CartTest", "Each(n: 2)"), ("Shop.CartTest", "Adds")],
            format!(
                "dotnet test --logger trx --filter {}",
                q("FullyQualifiedName=Shop.CartTest.Adds|FullyQualifiedName=Shop.CartTest.Each")
            ),
        ),
        (
            "php vendor/bin/phpunit",
            vec![(r"Shop\CartTest", "testEach with data set \"two\"")],
            format!(
                "php vendor/bin/phpunit --filter {}",
                q(r"/^(Shop\\CartTest::testEach)( with data set .*)?$/")
            ),
        ),
        (
            "bundle exec rspec",
            vec![("spec/cart_spec.rb", "Cart adds")],
            format!("bundle exec rspec -e {} spec/cart_spec.rb", q("Cart adds")),
        ),
        (
            "bundle exec rake test TESTOPTS=-v",
            vec![("CartTest", "test_adds")],
            format!(
                "bundle exec rake test {}",
                q("TESTOPTS=-v --name='/^(CartTest#test_adds)$/'")
            ),
        ),
        (
            "bundle exec rails test -v",
            vec![("CartTest", "test_adds")],
            format!(
                "bundle exec rails test -v -n {}",
                q("/^(CartTest#test_adds)$/")
            ),
        ),
        (
            "swift test",
            vec![("CartTests", "testAdds"), ("ShopTests.Basket", "adds()")],
            format!(
                "swift test --filter {} --filter {}",
                q("CartTests/testAdds$"),
                q(r"ShopTests\.Basket[./]adds\(")
            ),
        ),
        (
            "cmake -S . -B build && cmake --build build && ctest --test-dir build",
            vec![("", "it breaks")],
            format!(
                "cmake -S . -B build && cmake --build build && ctest --test-dir build -R {}",
                q("^(it breaks)$")
            ),
        ),
        (
            "mix test --trace",
            vec![("test/a.exs", "test cart adds")],
            format!("mix test --trace --only {}", q("test:test cart adds")),
        ),
        (
            "dart test",
            vec![("test/cart_test.dart", "cart adds")],
            format!(
                "dart test --name {} test/cart_test.dart",
                q("^(cart adds)$")
            ),
        ),
    ];
    let mut wrong = Vec::new();
    for (command, tests, expected) in cases {
        let made = again(command, &shop.0, &tests);
        if made.as_ref() != Some(&expected) {
            wrong.push(format!("{command}\n  {made:?}\n  {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // From a folder of the project, where the files have another name.
    let inside = "cd spec && ruby -S rspec";
    let made = again(inside, &shop.0, &[("spec/cart_spec.rb", "Cart adds")]);
    assert_eq!(made, None, "`ruby -S` may be anything");
    let made = again(
        "cd spec && rspec",
        &shop.0,
        &[("spec/cart_spec.rb", "Cart adds")],
    );
    assert_eq!(
        made.unwrap(),
        format!("cd spec && rspec -e {} cart_spec.rb", q("Cart adds"))
    );

    // Each filter of Gradle is of one module.
    shop.write("settings.gradle.kts", "include(\"cart\",\n  \":till\")\n");
    let tests = [("shop.CartTest", "adds"), ("shop.TillTest", "opens()")];
    assert_eq!(
        again("gradle cleanTest test --continue", &shop.0, &tests).unwrap(),
        "gradle :cart:cleanTest :cart:test --tests shop.CartTest.adds \
         :till:cleanTest :till:test --tests shop.TillTest.opens --continue"
    );
    let unknown = again("gradle cleanTest test", &shop.0, &[("shop.Other", "adds")]);
    assert_eq!(unknown, None);
}

#[test]
fn runs_nothing_again_when_it_is_not_sure() {
    let nowhere = Path::new("nowhere");
    let refused = |command: &str, tests: &[Named]| {
        let made = again(command, nowhere, tests);
        assert_eq!(made, None, "{command}");
    };
    let one = [("shop", "tests::adds")];
    // What comes after, or around, is not known; nor what a script runs.
    refused("cargo test; rm -r target", &one);
    refused("cargo test | tee log", &one);
    refused("cargo test $(cat options)", &one);
    refused("make test", &one);
    refused("npm test", &one);
    refused("cargo nextest run", &one);
    refused("zig build test --summary all", &[("root", "adds")]);
    // A package that does not build has no test.
    refused("cargo test", &[("shop", "shop")]);
    refused("cargo test", &[]);
    // A file that is no longer there, and two names for a tool that takes one.
    refused("python -m pytest", &[("tests/test_gone.py", "test_a")]);
    refused("facile test", &[("a.ry", "one"), ("a.ry", "two")]);
    // More of them than a line can hold.
    let names: Vec<String> = (0..900).map(|i| format!("tests::adds_{i}")).collect();
    let many: Vec<Named> = names.iter().map(|name| ("shop", &**name)).collect();
    refused("cargo test", &many);
    assert!(again("cargo test", nowhere, &many[..100]).is_some());
}

/// The name of a test is that of somebody's project: a shell must read it as a
/// word, and nothing in it.
#[test]
#[cfg(unix)]
fn the_name_of_a_test_runs_nothing() {
    let name = "a $(touch made) `touch made` '; touch made; ' \" && touch made # %PATH% !x";
    let shop = Shop::with(&[
        ("a.test.js", ""),
        ("test_a.py", ""),
        ("a.ry", ""),
        ("a_spec.rb", ""),
    ]);
    for (command, suite) in [
        ("cargo test", "shop"),
        ("python -m pytest", "test_a.py"),
        ("python -m unittest", "test_a.py"),
        ("go test ./...", "a.b/$(touch made)"),
        ("rythme test", "a.ry"),
        ("facile test", "a.ry"),
        ("npx jest", "a.test.js"),
        ("npx vitest run", "a.test.js"),
        ("npx mocha", ""),
        ("node --test", ""),
        ("mvn test", "Cart$(touch${IFS}made)"),
        ("gradle test", "Cart$(touch${IFS}made)"),
        ("dotnet test", "Cart"),
        ("rspec", "a_spec.rb"),
        ("rake test", "Cart;touch made"),
        ("rails test", "Cart`touch made`"),
        ("ctest", ""),
        ("mix test", "a.exs"),
    ] {
        let Some(made) = again(command, &shop.0, &[(suite, name)]) else {
            continue;
        };
        // The same words, given to a program that does nothing.
        let harmless = format!("true {made}");
        let ran = runs(&shop.0, &harmless);
        assert!(!shop.0.join("made").exists(), "{made}");
        assert_eq!(ran.exit, Some(0), "{made}\n{}", ran.tail);
    }
}

fn a_run(part_of: Option<&str>, results: &[(&str, Outcome)]) -> Run {
    let result = |(name, outcome): &(&str, Outcome)| TestResult {
        suite: "shop".into(),
        name: (*name).into(),
        outcome: *outcome,
        ms: None,
        message: String::new(),
        shots: Vec::new(),
    };
    Run {
        command: "cargo test".into(),
        part_of: part_of.map(str::to_owned),
        state: Some("one".into()),
        results: results.iter().map(result).collect(),
        ..Run::default()
    }
}

/// One test run again does not make those that still fail forgotten.
#[test]
fn a_part_run_again_changes_what_it_ran_only() {
    use Outcome::{Failed, Passed};
    let part = Some("cargo test");
    let whole = a_run(None, &[("a", Failed), ("b", Failed), ("c", Passed)]);
    let mut runs = vec![a_run(None, &[("old", Failed)]), whole.clone()];
    push(&mut runs, a_run(part, &[("b", Passed)]));
    push(&mut runs, a_run(part, &[("d", Failed)]));
    let after = now(&runs).unwrap();
    assert_eq!(
        told(&after.results),
        [
            "! shop | a |",
            "+ shop | b |",
            "+ shop | c |",
            "! shop | d |"
        ]
    );
    assert_eq!((after.part_of, after.state.as_deref()), (None, Some("one")));
    // In the order of the whole run, whatever ran last.
    let names: Vec<String> = analyse(&runs).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["a", "b", "c", "d", "old"]);
    // The command to propose is that of all of them.
    let mut one = a_run(Some("cargo test"), &[]);
    one.command = "cargo test -- --exact b".into();
    assert_eq!(one.command_again(), Some("cargo test"));
    // The code changed since: nobody knows for all of them.
    runs[3].state = Some("two".into());
    assert_eq!(now(&runs).unwrap().state, None);
    assert_eq!(now(&[]), None);

    // However many times one is run again, the whole runs stay.
    for _ in 0..3 * MOST_RUNS {
        push(&mut runs, a_run(part, &[("b", Passed)]));
    }
    assert_eq!(runs.len(), 2 + MOST_PARTS);
    assert_eq!(runs[1], whole);
}

#[test]
fn what_a_part_was_of_is_kept_without_its_secrets() {
    let shop = Shop::with(&[]);
    let history = History {
        file: shop.0.join("runs.jsonl"),
        older: Vec::new(),
    };
    let secret = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
    let whole = a_run(None, &[("a", Outcome::Failed)]);
    history.add(&whole).unwrap();
    for _ in 0..MOST_PARTS + 5 {
        let command = format!("TOKEN={secret} cargo test");
        history
            .add(&a_run(Some(&command), &[("a", Outcome::Passed)]))
            .unwrap();
    }
    let kept = history.read().unwrap();
    assert_eq!(
        (kept.len(), &kept[0].results),
        (1 + MOST_PARTS, &whole.results)
    );
    assert_eq!(kept[1].command_again(), None);
    let text = std::fs::read_to_string(&history.file).unwrap();
    assert!(!text.contains(&secret));
    // Runs that are not parts are written as before.
    assert!(!text.lines().next().unwrap().contains("part_of"), "{text}");
}

fn wrote(file: &str, text: &str) -> Vec<String> {
    let tests = written(Path::new(file), text).into_iter();
    let one = |t: Written| format!("{} {} | {}", t.line, t.suite.unwrap_or_default(), t.name);
    tests.map(one).collect()
}

#[test]
fn finds_the_tests_where_they_are_written() {
    let java = r#"package shop.cart;

/** @Test is said here. */
public class CartTest {
    // @Test
    void helper(int n) {}

    @Test
    @DisplayName("it (adds)")
    void adds() {
        assertEquals(3, cart.total());
    }

    @ParameterizedTest @ValueSource(ints = {1, 2})
    public void each(int n) throws Exception {
    }

    @Nested
    class Empty {
        @org.junit.jupiter.api.Test void isEmpty() {}
    }

    @RepeatedTest(3)
    void again() {}
}
"#;
    assert_eq!(
        wrote("src/test/java/shop/cart/CartTest.java", java),
        [
            "9 shop.cart.CartTest | adds",
            "14 shop.cart.CartTest | each",
            "19 shop.cart.CartTest$Empty | isEmpty",
            "23 shop.cart.CartTest | again",
        ]
    );
    let kotlin = "package shop\n\nclass CartTest {\n    @Test\n    fun `it adds`() = runTest {\n    }\n\n    @Test fun later() {}\n    fun no() {}\n}\n";
    assert_eq!(
        wrote("CartTest.kt", kotlin),
        ["4 shop.CartTest | it adds", "7 shop.CartTest | later"]
    );
    let csharp = "\u{feff}namespace Shop.Tests\r\n{\r\n    public class CartTest\r\n    {\r\n        [Fact(Skip = \"later\")]\r\n        public async Task Adds()\r\n        {\r\n        }\r\n\r\n        [Theory]\r\n        [InlineData(1, \"(a\")]\r\n        public void Each(int n, string s) => No();\r\n\r\n        public void No() {}\r\n    }\r\n}\r\n";
    assert_eq!(
        wrote("CartTest.cs", csharp),
        [
            "5 Shop.Tests.CartTest | Adds",
            "11 Shop.Tests.CartTest | Each"
        ]
    );
    let php = "<?php\nnamespace Shop\\Tests;\n\nfinal class CartTest extends TestCase\n{\n    public function testAdds(): void\n    {\n    }\n\n    #[Test]\n    public function itStops(): void {}\n\n    private function helper() {}\n}\n";
    assert_eq!(
        wrote("tests/CartTest.php", php),
        [
            r"5 Shop\Tests\CartTest | testAdds",
            r"10 Shop\Tests\CartTest | itStops"
        ]
    );
    assert_eq!(wrote("src/Cart.php", php), [""; 0]);
    let swift = "import XCTest\nimport Testing\n\nfinal class CartTests: XCTestCase {\n    func testAdds() throws {}\n    func helper() {}\n}\n\n@Suite struct Basket {\n    @Test(\"it (adds)\") func adds() {}\n    @Test\n    func empty() async {}\n}\n";
    assert_eq!(
        wrote("Tests/CartTests.swift", swift),
        [
            "4 CartTests | testAdds",
            "9 Basket | adds()",
            "11 Basket | empty()"
        ]
    );
}

#[test]
fn finds_the_tests_named_with_a_sentence() {
    let js = "import { test } from \"vitest\";\n\ndescribe(\"cart\", () => {\n  describe.skip('empty', function () {\n    it(\"has a \\\"total\\\"\", async () => {});\n  });\n  for (const n of [1]) {\n    test(`each ${n}`, () => {});\n  }\n  it.each([1, 2])(\"adds %i\", () => {});\n  test.only(\n    \"alone\",\n    () => {},\n  );\n});\ndescribe.each([1])(\"of %i\", () => {\n  test(\"unknown\", () => {});\n});\ntest(\"after\", () => {});\n";
    let found = [
        "4  | cart empty has a \"total\"",
        "10  | cart alone",
        "18  | after",
    ];
    assert_eq!(wrote("src/cart.test.ts", js), found);
    assert_eq!(wrote("test/cart.js", js), found);
    assert_eq!(wrote("src/cart.js", js), [""; 0], "no file of tests");
    let pages = "test.describe('cart', () => {\n  test.describe.serial('empty', () => {\n    test('is 0', { tag: '@fast' }, async ({ page }) => {});\n  });\n  test.fixme('later', async () => {});\n});\ntest.skip(isMobile, 'too small');\n";
    let found = ["2  | cart empty is 0", "4  | cart later"];
    assert_eq!(wrote("tests/cart.spec.js", pages), found);
    let rspec = "RSpec.describe Shop::Cart do\n  it \"adds\" do\n  end\n\n  describe \"#total\" do\n    context 'when empty' do\n      it('is 0') { expect(0).to eq 0 }\n    end\n    it { is_expected.to be }\n  end\nend\n\ndescribe Till, \"open\" do\n  specify \"rings\" do\n  end\nend\n";
    assert_eq!(
        wrote("spec/cart_spec.rb", rspec),
        [
            "1  | Shop::Cart adds",
            "6  | Shop::Cart#total when empty is 0",
            "13  | Till open rings",
        ]
    );
    let ruby = "module Shop\n  class CartTest < Minitest::Test\n    def test_adds\n    end\n\n    test \"it is  empty\" do\n    end\n\n    def helper; end\n  end\nend\n";
    assert_eq!(
        wrote("test/cart_test.rb", ruby),
        [
            "2 Shop::CartTest | test_adds",
            "5 Shop::CartTest | test_it_is_empty"
        ]
    );
    let dart = "void main() {\n  test('adds', () {});\n  group('cart', () {\n    testWidgets(\n        'shows', (tester) async {});\n  });\n}\n";
    assert_eq!(
        wrote("test/cart_test.dart", dart),
        ["1  | adds", "3  | cart shows"]
    );
    let elixir = "defmodule CartTest do\n  test \"adds\" do\n  end\n\n  describe \"empty\" do\n    test \"is 0\", %{cart: cart} do\n    end\n  end\nend\n";
    assert_eq!(
        wrote("test/cart_test.exs", elixir),
        ["1  | test adds", "5  | test empty is 0"]
    );
    let bats = "#!/usr/bin/env bats\n@test \"adds (a bit)\" {\n  true\n}\n# @test \"no\" {\n";
    assert_eq!(wrote("test/cart.bats", bats), ["1  | adds (a bit)"]);
    // One that nobody closes, or that is not in this language.
    assert_eq!(wrote("a.test.js", "test(\"adds"), [""; 0]);
    assert_eq!(wrote("a.test.js", "test("), [""; 0]);
    assert_eq!(wrote("a.txt", "test(\"adds\")"), [""; 0]);
}

#[test]
fn the_test_at_a_line_is_the_one_it_is_in() {
    let text = "class CartTest {
    /** It adds. */
    @Test
    void adds() {
        total();

    }

    void helper() {
    }

    @Test
    void later()
    {
        total();
    }
}";
    let at = [3, 12];
    let on = |line: usize| around(text, &at, line);
    assert_eq!([on(1), on(2), on(3), on(4), on(6)], [Some(0); 5]);
    assert_eq!([on(0), on(8), on(9), on(16)], [None; 4]);
    assert_eq!([on(11), on(12), on(13), on(14), on(15)], [Some(1); 5]);
    assert_eq!((around(text, &[], 3), on(90)), (None, None));
}

#[test]
fn a_file_is_tested_by_the_nearest_project_of_its_language() {
    let shop = Shop::with(&[
        ("Cargo.toml", "[package]\nname = \"shop\"\n"),
        ("till/pom.xml", "<project/>"),
        ("till/src/test/java/shop/TillTest.java", ""),
        ("web/package.json", r#"{"devDependencies": {"jest": "30"}}"#),
        ("package.json", r#"{"devDependencies": {"vitest": "4"}}"#),
    ]);
    let of = |file: &str| {
        let tool = for_file(&shop.0, Path::new(file), &|inside| {
            !inside.ends_with("held")
        });
        tool.map(|s| to_read(&s.command))
    };
    assert_eq!(of("src/lib.rs").unwrap(), "cargo test --no-fail-fast");
    assert_eq!(of("till/src/A.java").unwrap(), "cd till && mvn test -fae");
    assert_eq!(of("web/a.test.js").unwrap(), "cd web && npx jest");
    assert_eq!(of("a.test.js").unwrap(), "npx vitest run");
    // Not with the tool of another language.
    assert_eq!(
        (of("a.swift"), of("other/A.java"), of("README.md")),
        (None, None, None)
    );
}
