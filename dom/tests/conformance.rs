//! html5lib tree construction format (see html5lib/README.md).
//! Compare DOMs, not the checker-specific diagnostic strings.
use browser_dom::{Document, Kind, Namespace, NodeId, ParseOptions};
use std::{fmt::Write, fs, path::Path};

fn describe(doc: &Document, id: NodeId, depth: usize, out: &mut String) {
    let indent = format!("| {}", "  ".repeat(depth));
    let n = doc.node(id);
    match &n.kind {
        Kind::Document => unreachable!(),
        Kind::Text { data } => writeln!(out, "{indent}\"{data}\"").unwrap(),
        Kind::Comment { data } => writeln!(out, "{indent}<!-- {data} -->").unwrap(),
        Kind::Doctype { name } => {
            write!(out, "{indent}<!DOCTYPE {name}").unwrap();
            if !(doc.public_id.is_empty() && doc.system_id.is_empty()) {
                write!(out, " \"{}\" \"{}\"", doc.public_id, doc.system_id).unwrap();
            }
            out.push_str(">\n")
        }
        Kind::Element {
            name,
            namespace,
            attributes,
        } => {
            let prefix = match namespace {
                Namespace::Html => "",
                Namespace::Svg => "svg ",
                Namespace::MathMl => "math ",
            };
            writeln!(out, "{indent}<{prefix}{name}>").unwrap();
            let mut sorted = Vec::new();
            for (q, v) in attributes {
                let key = match doc.attribute_namespace(id, q) {
                    None => q.clone(),
                    Some(uri) => {
                        let prefix = match uri {
                            "http://www.w3.org/1999/xlink" => "xlink",
                            "http://www.w3.org/XML/1998/namespace" => "xml",
                            "http://www.w3.org/2000/xmlns/" => "xmlns",
                            _ => panic!("unexpected namespace {uri}"),
                        };
                        let local = q.rsplit(':').next().unwrap();
                        format!("{prefix} {local}")
                    }
                };
                sorted.push((key, v));
            }
            sorted.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            for (k, v) in sorted {
                writeln!(out, "{indent}  {k}=\"{v}\"").unwrap();
            }
        }
    }
    for &child in &n.children {
        describe(doc, child, depth + 1, out);
    }
    if let Some(content) = doc.template_content(id) {
        writeln!(out, "{indent}  content").unwrap();
        for &child in &doc.node(content).children {
            describe(doc, child, depth + 2, out);
        }
    }
}
fn dump(doc: &Document) -> String {
    let mut out = String::new();
    for &id in &doc.node(doc.root()).children {
        describe(doc, id, 0, &mut out);
    }
    out
}

#[test]
fn html5lib_tree_construction() {
    let mut files: Vec<_> =
        fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/html5lib"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "dat"))
            .collect();
    files.sort();
    assert_eq!(files.len(), 57);
    let (mut total, mut cases, mut failed) = (0, 0, 0);
    for path in files {
        let data = fs::read_to_string(&path).unwrap();
        let file = path.file_name().unwrap().to_str().unwrap();
        for (i, case) in data
            .strip_prefix("#data\n")
            .unwrap()
            .split("\n\n#data\n")
            .enumerate()
        {
            cases += 1;
            let (input, rest) = if let Some(r) = case.strip_prefix("#errors\n") {
                ("", r)
            } else {
                case.split_once("\n#errors\n").unwrap()
            };
            let (metadata, tree) = rest
                .split_once("#document\n")
                .unwrap_or_else(|| (rest.strip_suffix("#document").unwrap(), ""));
            let expected = tree.trim_end_matches('\n');
            let mut settings = ParseOptions::default();
            if let Some((_, line)) = metadata.split_once("#document-fragment\n") {
                let context = line.lines().next().unwrap();
                let (ns, name) = match context.split_once(' ') {
                    Some(("svg", name)) => (Namespace::Svg, name),
                    Some(("math", name)) => (Namespace::MathMl, name),
                    _ => (Namespace::Html, context),
                };
                settings = settings.in_context(ns, name);
            }
            for scripting in [false, true] {
                if metadata.contains(if scripting {
                    "#script-off"
                } else {
                    "#script-on"
                }) {
                    continue;
                }
                settings.scripting = scripting;
                total += 1;
                let doc = settings
                    .parse(input)
                    .unwrap_or_else(|e| panic!("{file} case {} {e:?}", i + 1));
                let actual = dump(&doc);
                if actual.trim_end_matches('\n') != expected {
                    failed += 1;
                    eprintln!(
                        "Mismatch {file} case {} scripting={scripting} input={input:?}\nexpected {expected:?}\nreceived {actual:?}",
                        i + 1
                    );
                }
            }
        }
    }
    eprintln!("Ran {total} configurations across {cases} cases, {failed} mismatches");
    assert_eq!((cases, total), (1792, 3549));
    assert_eq!(failed, 0);
}

#[test]
fn html5lib_encoding() {
    let opts = ParseOptions {
        fallback_encoding: Some("windows-1252".into()),
        ..Default::default()
    };
    let mut tested = 0;
    let mut failed = 0;
    for name in ["tests1.dat", "tests2.dat", "test-yahoo-jp.dat"] {
        let bytes = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/html5lib/encoding")
                .join(name),
        )
        .unwrap();
        // Use a reversible one-byte mapping when splitting binary fixture data.
        let cases = bytes.iter().map(|&b| char::from(b)).collect::<String>();
        for (i, case) in cases.split("#data\n").skip(1).enumerate() {
            let (source, suffix) = case.split_once("\n#encoding\n").unwrap();
            let expected = suffix.lines().next().unwrap();
            let data: Vec<u8> = source.chars().map(|c| c as u8).collect();
            let doc = opts.parse_bytes(&data, None).unwrap();
            let actual = doc.encoding.unwrap();
            if !actual.eq_ignore_ascii_case(expected) {
                eprintln!(
                    "Encoding {name} case {} expected {expected} got {actual}",
                    i + 1
                );
                failed += 1;
            }
            tested += 1;
        }
    }
    eprintln!("Ran {tested} encoding cases, {failed} mismatches");
    assert_eq!((tested, failed), (82, 0));
}
