use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

fn command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_domparse"))
}

fn stdout(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn pipe(input: &[u8], mode: &str) -> String {
    let mut child = command()
        .args(["-", mode])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    stdout(child.wait_with_output().unwrap())
}

#[test]
fn saved_file_summary_and_script_isolation() {
    let result = stdout(
        command()
            .args(["--file", "../examples/demo.html"])
            .output()
            .unwrap(),
    );
    assert!(result.contains("A reading list"));
    assert!(result.contains("Links     2"));
    assert!(result.contains("Scripts   1"));
    assert!(!result.contains("This script"));
}

#[test]
fn tree_shows_structural_nesting_and_omits_script_payload() {
    let text = pipe(b"<p>x<b>bold</b></p><script>ignored</script>", "--tree");
    assert!(text.contains("    <body>\n      <p>\n        #text \"x\"\n        <b>"));
    assert!(text.contains("#text (7 bytes)"));
    assert!(!text.contains("ignored"));
}

#[test]
fn tree_preserves_bengali_combining_marks_and_quotes() {
    let tree = pipe(
        "<p title='গল্প'>বাংলা &quot;গল্প&quot;</p>".as_bytes(),
        "--tree",
    );
    assert!(tree.contains("title=\"গল্প\""));
    assert!(tree.contains("বাংলা \\\"গল্প\\\""));
}

#[test]
fn flat_json_is_machine_readable() {
    let json = pipe(b"<p id='intro'>hi</p>", "--json");
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    let nodes = parsed["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["type"], "document");
    assert_eq!(nodes[4]["attributes"]["id"], "intro");
    assert_eq!(nodes[5]["parent"], 4);
    assert_eq!(nodes[5]["data"], "hi");
}

#[test]
fn honors_meta_encoding_and_skips_comment_lookalikes() {
    let input = b"<!-- <meta charset=utf-8> --><meta http-equiv='Content-Type' content='text/html; charset=windows-1252'><p>caf\xe9";
    assert!(pipe(input, "--tree").contains("café"));
    assert!(
        pipe(
            b"\xef\xbb\xbf<meta charset=windows-1252><p>caf\xc3\xa9",
            "--tree"
        )
        .contains("café")
    );
}

#[test]
fn lists_href_values_without_resolving_them() {
    let result = stdout(
        command()
            .args(["--file", "../examples/demo.html", "--links"])
            .output()
            .unwrap(),
    );
    assert_eq!(result, "one.html\n../two.html\n");
    assert_eq!(
        pipe(b"<a href='../x?a=1&amp;b=2'>go</a>", "--links"),
        "../x?a=1&b=2\n"
    );
}

#[test]
fn bad_arguments_and_missing_files_report_errors() {
    for args in [
        vec!["--file"],
        vec!["--file", "nonexistent.html"],
        vec!["--tree", "--json", "-"],
        vec!["file:///foo"],
    ] {
        let output = command().args(args).output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn a_web_address_is_rejected_as_input() {
    let output = command().arg("https://example.com/").output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--file"));
}

#[test]
fn links_and_external_scripts_are_data_only() {
    let input = b"<title>local</title><script src='https://example.invalid/x.js'></script><a href='https://example.invalid/a'>go</a>";
    assert_eq!(pipe(input, "--links"), "https://example.invalid/a\n");
    let dom = pipe(input, "--tree");
    assert!(dom.contains("<script src=\"https://example.invalid/x.js\">"));
}

#[test]
fn file_and_stdin_produce_identical_json() {
    let path = "../examples/demo.html";
    let bytes = std::fs::read(path).unwrap();
    let from_file = stdout(command().args(["--file", path, "--json"]).output().unwrap());
    assert_eq!(from_file, pipe(&bytes, "--json"));
}

fn run_with(input: &[u8], args: &[&str]) -> Output {
    let mut child = command()
        .arg("-")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn fragment_and_character_encoding_flags() {
    let table = stdout(run_with(
        b"<td>caf\xe9",
        &[
            "--fragment",
            "table",
            "--encoding",
            "windows-1252",
            "--html",
        ],
    ));
    assert_eq!(table, "<tbody><tr><td>café</td></tr></tbody>");
    let raw = stdout(run_with(
        b"<p>\x82\xa0",
        &["--fallback", "shift_jis", "--text"],
    ));
    assert_eq!(raw, "あ");
    let svg = stdout(run_with(
        b"<lineargradient/>",
        &["--fragment", "svg:svg", "--html"],
    ));
    assert_eq!(svg, "<linearGradient></linearGradient>");
}

#[test]
fn reference_discovery_preserves_attribute_values() {
    let html=b"<base href='/a/'><template><img src=skip></template><link rel=stylesheet href='b.css'><img src='p.jpg' srcset='q.jpg 2x'><svg><a xlink:href='next'>go</a></svg>";
    let out = pipe(html, "--references");
    let rows: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 5);
    assert_eq!(rows[0]["value"], "/a/");
    assert_eq!(rows[1]["value"], "b.css");
    assert_eq!(rows[3]["attribute"], "srcset");
    assert_eq!(rows[3]["value"], "q.jpg 2x");
    assert_eq!(pipe(html, "--links"), "next\n");
}

#[test]
fn shadow_tree_and_diagnostics_are_separate_views() {
    let html = b"<!doctype html><div><template shadowrootmode=closed>Hide</template>Body</div>";
    let tree = stdout(run_with(html, &["--shadow-roots", "--tree"]));
    assert!(tree.contains("#shadow-root (closed)"));
    assert!(tree.contains("Hide"));
    assert_eq!(
        stdout(run_with(html, &["--shadow-roots", "--text"])),
        "Body"
    );
    assert!(pipe(b"<!doctype html>\n<p><b><i></b></i>", "--errors").contains("Line 2"));
    let out = stdout(run_with(
        b"<body><noscript><p>text</p></noscript>",
        &["--scripting", "--text"],
    ));
    assert_eq!(out, "<p>text</p>");
}

#[test]
fn ambiguous_or_unknown_options_fail_cleanly() {
    for args in [
        &["--fragment", "table", "--srcdoc"][..],
        &["--fragment", "div", "--shadow-roots"],
        &["--fragment", "bad name"],
        &["--encoding", "does-not-exist"],
        &["--references", "--links"],
        &["--fragment"],
        &["--encoding"],
        &["--fallback"],
    ] {
        let result = run_with(b"", args);
        assert!(!result.status.success(), "{args:?}");
        assert!(!result.stderr.is_empty());
        assert!(result.stdout.is_empty());
    }
}
