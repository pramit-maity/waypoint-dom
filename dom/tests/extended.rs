use browser_dom::{
    Document, Kind, Mode, Namespace, ParseError, ParseOptions, parse, parse_bytes, parse_fragment,
};

fn verify(d: &Document) {
    let mut pending = vec![(d.root(), None)];
    let mut visited = vec![false; d.len()];
    while let Some((id, parent)) = pending.pop() {
        assert!(!std::mem::replace(&mut visited[id.index()], true));
        let n = d.node(id);
        assert_eq!(n.parent, parent);
        pending.extend(n.children.iter().map(|&v| (v, Some(id))));
        if let Some(t) = d.template_content(id) {
            pending.push((t, None))
        }
        if let Some(s) = d.shadow_root(id) {
            pending.push((s.root, None))
        }
    }
    assert!(visited.iter().all(|v| *v));
}

#[test]
fn template_subtrees_are_separate() {
    let d =
        parse("<body><template><em id=x>X</em><template>N</template></template><b id=x>Y").unwrap();
    verify(&d);
    assert_eq!(d.text_content(d.body()), "Y");
    assert_eq!(
        d.node(d.get_element_by_id("x").unwrap()).tag_name(),
        Some("b")
    );
    assert_eq!(d.by_tag("template").count(), 1);
    let host = d.by_tag("template").next().unwrap();
    assert!(d.node(host).children.is_empty());
    let content = d.template_content(host).unwrap();
    assert_eq!(d.text_content(content), "X");
    assert_eq!(
        d.inner_html(host),
        "<em id=\"x\">X</em><template>N</template>"
    );
    assert_eq!(parse(&d.to_html()).unwrap().to_html(), d.to_html());
}

#[test]
fn declarative_shadow_roots_are_opt_in_and_preserve_light_content() {
    let source = "<main><template shadowrootmode=OPEN shadowrootdelegatesfocus><b id=private>X</b></template>Y<template shadowrootmode=closed>Z</template></main>";
    assert_eq!(parse(source).unwrap().by_tag("template").count(), 2);
    let d = ParseOptions {
        shadow_roots: true,
        ..Default::default()
    }
    .parse(source)
    .unwrap();
    verify(&d);
    let host = d.by_tag("main").next().unwrap();
    let root = d.shadow_root(host).unwrap();
    assert!(root.delegates_focus);
    assert_eq!(root.mode, "open");
    assert_eq!(d.text_content(root.root), "X");
    assert_eq!(d.text_content(host), "Y");
    assert!(d.get_element_by_id("private").is_none());
    assert_eq!(d.by_tag("template").count(), 1);
}

#[test]
fn fragments_respect_context() {
    let table = parse_fragment("<td>Cell", "TABLE").unwrap();
    verify(&table);
    assert_eq!(table.to_html(), "<tbody><tr><td>Cell</td></tr></tbody>");
    assert_eq!(table.body(), table.root());
    assert_eq!(parse_fragment("<tr>", "").unwrap_err(), ParseError::Context);
    assert_eq!(
        parse_fragment("<input><b>first<input disabled></b><option>next", "select")
            .unwrap()
            .to_html(),
        "<b>first</b><option>next</option>"
    );
    assert_eq!(
        parse_fragment("a<b&&c", "script").unwrap().to_html(),
        "a<b&&c"
    );
    assert_eq!(
        parse_fragment("<b>&lt;", "textarea").unwrap().to_html(),
        "&lt;b&gt;&lt;"
    );
}

#[test]
fn namespaces_and_integration_points() {
    let d = ParseOptions::default()
        .in_context(Namespace::Svg, "svg")
        .parse("<use xlink:href='#shape'/><foreignObject><p class='hi there'>text")
        .unwrap();
    verify(&d);
    let n = d.by_tag("use").next().unwrap();
    assert_eq!(
        d.attribute_namespace(n, "xlink:href"),
        Some("http://www.w3.org/1999/xlink")
    );
    assert_eq!(d.node(n).attribute("xlink:href"), Some("#shape"));
    let p = d.by_class("there").next().unwrap();
    assert!(matches!(
        d.node(p).kind,
        Kind::Element {
            namespace: Namespace::Html,
            ..
        }
    ));
    assert_eq!(d.ancestors(p).count(), 2);
    assert_eq!(d.by_class("her").count(), 0);
    let d = ParseOptions::default()
        .in_context(Namespace::MathMl, "math")
        .parse("<mi>x</mi><annotation-xml encoding='text/html'><p>text")
        .unwrap();
    assert_eq!(d.by_tag("p").count(), 1);
}

#[test]
fn frameset_replaces_body_without_orphans() {
    let d = parse("<!--test--><!doctype html><head></head><frameset><frame></frameset>").unwrap();
    verify(&d);
    assert_eq!(d.node(d.body()).tag_name(), Some("frameset"));
    assert_eq!(d.node(d.head()).tag_name(), Some("head"));
    assert_eq!(d.mode, Mode::Standards);
}

#[test]
fn static_select_clones_the_selected_option() {
    let d = parse(
        "<select><button><selectedcontent></button><option>A<option selected><i>Y</i></select>",
    )
    .unwrap();
    verify(&d);
    let n = d.by_tag("selectedcontent").next().unwrap();
    assert_eq!(d.inner_html(n), "<i>Y</i>");
    assert_eq!(d.by_tag("i").count(), 2);
}

#[test]
fn scripting_changes_only_the_parse() {
    let html =
        "<body><noscript><p>fallback</p></noscript><script>document.write('<i>no</i>')</script>";
    assert_eq!(parse(html).unwrap().by_tag("p").count(), 1);
    let d = ParseOptions {
        scripting: true,
        ..Default::default()
    }
    .parse(html)
    .unwrap();
    assert_eq!(d.by_tag("p").count() + d.by_tag("i").count(), 0);
    assert!(d.to_html().contains("<noscript><p>fallback</p></noscript>"));
    let srcdoc = ParseOptions {
        iframe_srcdoc: true,
        ..Default::default()
    }
    .parse("<p>text")
    .unwrap();
    assert_eq!(srcdoc.mode, Mode::Standards);
    assert_eq!(parse("<p>text").unwrap().mode, Mode::Quirks);
}

#[test]
fn serialization_keeps_raw_text_and_public_identifiers() {
    let s = r#"<!DOCTYPE html PUBLIC "x" "sys"><p title="&quot; &amp; &lt;">&lt;hi&gt;&nbsp;<br><script>a<b&&b>0</script>"#;
    let d = parse(s).unwrap();
    assert!(
        d.to_html()
            .starts_with("<!DOCTYPE html PUBLIC \"x\" \"sys\">")
    );
    assert!(
        d.to_html()
            .contains("&lt;hi&gt;&nbsp;<br><script>a<b&&b>0</script>")
    );
    assert!(!d.to_html().contains("</br>"));
    assert_eq!(parse(&d.to_html()).unwrap().to_html(), d.to_html());
}

#[test]
fn input_chunk_boundaries_and_markers() {
    let pad = "x".repeat(2048 - 3);
    for tail in ["\u{feff}a", "বেলা", "世界", "\r\nZ", "🙂"] {
        let d = parse(&format!("\u{feff}<p>{pad}{tail}")).unwrap();
        assert_eq!(
            d.text_content(d.body()),
            format!("{pad}{}", tail.replace("\r\n", "\n"))
        );
    }
    for pad in 2035..2050 {
        let s = format!("<p>{}&NotEqualTilde;🙂\r\nb", "x".repeat(pad));
        let d = parse(&s).unwrap();
        assert!(d.text_content(d.body()).ends_with("≂\u{338}🙂\nb"));
    }
    let d = parse_bytes(b"\xef\xbb\xbf\xef\xbb\xbfA", None).unwrap();
    assert_eq!(d.text_content(d.body()), "\u{feff}A");
}

#[test]
fn transport_label_bom_and_legacy_fallback() {
    let d = parse_bytes(b"<meta charset='utf-8'><p>caf\xe9", Some("windows-1252")).unwrap();
    assert_eq!(d.text_content(d.body()), "café");
    let d = parse_bytes(b"\xff\xfe\x3c\0p\0>\0\xe9\0", Some("utf-8")).unwrap();
    assert_eq!(d.text_content(d.body()), "é");
    let d = parse_bytes(b"<p>\x80", None).unwrap();
    assert_eq!(d.text_content(d.body()), "€");
    assert_eq!(
        parse_bytes(b"x", Some("bogus-label")).unwrap_err(),
        ParseError::Encoding
    );
    let d = parse_bytes(b"<p>\x82\xa0", Some("shift_jis")).unwrap();
    assert_eq!(d.text_content(d.body()), "あ");
}

#[test]
fn lone_surrogates_are_replaced_at_byte_boundary() {
    for (units, expected) in [
        (&[0xdfff][..], "�"),
        (&[0xd800], "�"),
        (&[0x61, 0xdfff], "a�"),
        (&[0xd800, 0x61], "�a"),
    ] {
        for be in [false, true] {
            let mut b = if be {
                vec![0xfe, 0xff]
            } else {
                vec![0xff, 0xfe]
            };
            for &u in units {
                b.extend(if be {
                    u16::to_be_bytes(u)
                } else {
                    u16::to_le_bytes(u)
                });
            }
            let d = parse_bytes(&b, None).unwrap();
            assert!(d.decoding_errors);
            assert_eq!(d.text_content(d.body()), expected);
        }
    }
}

#[test]
fn diagnostics_and_parser_limits_are_bounded() {
    let d = parse(&"</bad>".repeat(400)).unwrap();
    assert!(d.error_count > 100);
    assert_eq!(d.diagnostics.len(), 100);
    assert_eq!(
        parse(&"<br>".repeat(250_001)).unwrap_err(),
        ParseError::NodeCount
    );
    let attrs = (0..5000).map(|i| format!(" a{i}")).collect::<String>();
    assert_eq!(
        parse(&format!("<div{attrs}")).unwrap_err(),
        ParseError::Attributes
    );
    let deep = (0..600).map(|_| "<template>").collect::<String>();
    assert_eq!(parse(&deep).unwrap_err(), ParseError::Depth);
}

#[test]
fn randomized_malformed_fragments_keep_graph_consistent() {
    let pieces = [
        "</table>",
        "<td>",
        "<table>",
        "<tr>",
        "<svg>",
        "</svg>",
        "<foreignObject>",
        "<mi>",
        "<math>",
        "<b>",
        "<i>",
        "</b>",
        "</i>",
        "<template>",
        "</template>",
        "<template shadowrootmode=open>",
        "<div>",
        "<select>",
        "<option>",
        "<selectedcontent>",
        "<p>",
        "</div>",
        "<font>",
        "</form>",
        "<form>",
        "<a>",
        "<nobr>",
        "<object>",
        "</p>",
        "<input>",
        "</select>",
        "<button>",
        "α",
        "&amp;",
        "\0",
        "<",
        "\"",
        "<!--",
        "-->",
        "\r\n",
        "<frameset>",
    ];
    let mut seed = 39929_u32;
    for turn in 0..2000 {
        let mut input = String::new();
        for _ in 0..42 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            input.push_str(pieces[seed as usize % pieces.len()]);
        }
        let opts = ParseOptions {
            scripting: turn % 2 == 0,
            shadow_roots: true,
            ..Default::default()
        };
        let opts = match turn % 4 {
            0 => opts.in_context(Namespace::Html, "select"),
            1 => opts.in_context(Namespace::Html, "table"),
            _ => opts,
        };
        let d = opts
            .parse(&input)
            .unwrap_or_else(|e| panic!("{turn} {input:?} {e:?}"));
        verify(&d);
        assert!(d.elements().count() < d.len());
    }
}
