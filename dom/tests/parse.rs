use browser_dom::{Document, Kind, Namespace, NodeId, ParseError, parse};

fn first(doc: &Document, name: &str) -> NodeId {
    doc.by_tag(name).next().unwrap()
}

fn check_tree(doc: &Document) {
    let mut visited = vec![false; doc.len()];
    assert_eq!(doc.node(doc.root()).parent, None);
    for id in doc.subtree(doc.root()) {
        assert!(!visited[id.index()], "duplicate edge or cycle at {id:?}");
        visited[id.index()] = true;
        for &child in &doc.node(id).children {
            assert_eq!(doc.node(child).parent, Some(id));
        }
    }
    assert!(visited.into_iter().all(|v| v), "found an orphan");
}

#[test]
fn empty_document_has_implied_structure() {
    let doc = parse("").unwrap();
    assert_eq!(doc.len(), 4);
    assert_eq!(doc.node(doc.root()).children, [doc.html()]);
    assert_eq!(doc.node(doc.html()).children, [doc.head(), doc.body()]);
    check_tree(&doc);
}

#[test]
fn preserves_mixed_text_and_nesting() {
    let doc = parse("<p id='g'>Hello <b>world</b>!</p>").unwrap();
    let p = doc.get_element_by_id("g").unwrap();
    assert_eq!(doc.node(p).children.len(), 3);
    assert_eq!(doc.node(first(&doc, "b")).parent, Some(p));
    assert_eq!(doc.text_content(p), "Hello world!");
    check_tree(&doc);
}

#[test]
fn attributes_support_quotes_boolean_and_first_duplicate_wins() {
    let doc = parse("<INPUT id='a>b' Id=other DATA-x=\"α β\" required title=hello>").unwrap();
    let input = doc.node(first(&doc, "input"));
    assert_eq!(input.attribute("ID"), Some("a>b"));
    assert_eq!(input.attribute("data-x"), Some("α β"));
    assert_eq!(input.attribute("required"), Some(""));
    assert_eq!(input.attribute("title"), Some("hello"));
    assert_eq!(input.attribute("missing"), None);
}

#[test]
fn comments_with_overlapping_dashes_do_not_swallow_the_next_tag() {
    for source in [
        "<!-- comment ---><p>after",
        "<!-- comment --!><p>after",
        "<!--><p>after",
    ] {
        let doc = parse(source).unwrap();
        assert_eq!(doc.text_content(first(&doc, "p")), "after");
        check_tree(&doc);
    }
}

#[test]
fn doctype_and_comment_order() {
    let doc = parse("<!DOCTYPE HTML><!-- a --><html><!-- b --><head></head><!-- c --><body></body></html><!-- d -->").unwrap();
    let children = &doc.node(doc.root()).children;
    assert_eq!(children.len(), 4);
    assert!(matches!(&doc.node(children[0]).kind, Kind::Doctype {name} if name == "html"));
    assert_eq!(children[2], doc.html());
    assert_eq!(doc.node(doc.html()).children.len(), 4);
    check_tree(&doc);
}

#[test]
fn named_numeric_and_two_codepoint_entities_are_decoded_once() {
    let doc =
        parse("<p>&amp;lt; &lt;b&gt; &copy; &#169; &#x1F642; &#128; &NotEqualTilde; &unknown;")
            .unwrap();
    assert_eq!(
        doc.text_content(doc.body()),
        "&lt; <b> © © 🙂 € \u{2242}\u{338} &unknown;"
    );
    assert!(doc.by_tag("b").next().is_none());
}

#[test]
fn ambiguous_entities_in_attributes_stay_literal() {
    let doc = parse("<a href='?a=1&copy=3&amp;x=4&copycat'>&copycat</a>").unwrap();
    let a = first(&doc, "a");
    assert_eq!(
        doc.node(a).attribute("href"),
        Some("?a=1&copy=3&x=4&copycat")
    );
    assert_eq!(doc.text_content(a), "©cat");
}

#[test]
fn invalid_numeric_references_are_bounded() {
    let doc = parse("&#0; &#xD800; &#999999999999999999999999999; &#x;").unwrap();
    assert_eq!(doc.text_content(doc.body()), "� � � &#x;");
}

#[test]
fn multilingual_title_and_newlines() {
    let doc =
        parse("\u{feff}<title>   বাংলা \n &amp;   English </title><p>你好\r\n🌍\r!</p>").unwrap();
    assert_eq!(doc.title().as_deref(), Some("বাংলা & English"));
    assert_eq!(doc.text_content(doc.body()), "你好\n🌍\n!");
    assert_eq!(doc.node(first(&doc, "title")).parent, Some(doc.head()));
}

#[test]
fn scripts_styles_and_rcdata_preserve_distinct_rules() {
    let doc = parse("<style>p > b {content:'&amp;'}</style><script>if (a<b) s='<img>&amp;';</SCRIPT><textarea>\n<b>&amp;</textarea>").unwrap();
    assert_eq!(
        doc.text_content(first(&doc, "script")),
        "if (a<b) s='<img>&amp;';"
    );
    assert_eq!(
        doc.text_content(first(&doc, "style")),
        "p > b {content:'&amp;'}"
    );
    assert_eq!(doc.text_content(first(&doc, "textarea")), "<b>&");
    assert_eq!(doc.by_tag("img").count(), 0);
    assert_eq!(doc.by_tag("b").count(), 0);
}

#[test]
fn double_escaped_script_does_not_absorb_the_next_paragraph() {
    let doc = parse("<script><!-- <script>a</script> --></script><p>ok").unwrap();
    assert_eq!(
        doc.text_content(first(&doc, "script")),
        "<!-- <script>a</script> -->"
    );
    assert_eq!(doc.text_content(doc.body()), "ok");
}

#[test]
fn void_elements_and_html_self_closing_slash() {
    let doc = parse("<div/><br><img src=x/><input disabled>tail</div>").unwrap();
    let div = first(&doc, "div");
    assert_eq!(doc.node(div).children.len(), 4);
    assert_eq!(doc.node(first(&doc, "img")).attribute("src"), Some("x/"));
    assert_eq!(doc.text_content(div), "tail");
}

#[test]
fn recovers_from_omitted_closing_tags() {
    let doc = parse("<p>intro<div>box</div><ul><li>one<li>two</ul><p>last").unwrap();
    assert_eq!(doc.text_content(first(&doc, "p")), "intro");
    let items: Vec<_> = doc.by_tag("li").map(|i| doc.text_content(i)).collect();
    assert_eq!(items, ["one", "two"]);
    assert_eq!(doc.by_tag("p").count(), 2);
    check_tree(&doc);
}

#[test]
fn implied_table_rows_and_cells() {
    let doc = parse("<table>intro<tr><td>A<td>B<tr><td>C</table>").unwrap();
    assert_eq!(doc.by_tag("tbody").count(), 1);
    assert_eq!(doc.by_tag("tr").count(), 2);
    assert_eq!(doc.by_tag("td").count(), 3);
    assert_eq!(doc.text_content(first(&doc, "table")), "ABC");
    assert_eq!(doc.text_content(doc.body()), "introABC");
    check_tree(&doc);
}

#[test]
fn nested_lists_keep_outer_items_open() {
    let doc = parse("<ol><li>first<ul><li>inner<li>more</ul><li>last</ol>").unwrap();
    assert_eq!(doc.text_content(first(&doc, "li")), "firstinnermore");
    assert_eq!(doc.by_tag("li").count(), 4);
}

#[test]
fn svg_foreign_object_and_math() {
    let doc = parse("<svg viewBox='0 0 1 1'><path/><foreignObject><p>x</p></foreignObject></svg><math><mi>y</mi></math>").unwrap();
    assert_eq!(
        doc.node(first(&doc, "svg")).attribute("viewBox"),
        Some("0 0 1 1")
    );
    for (tag, expected) in [
        ("path", Namespace::Svg),
        ("p", Namespace::Html),
        ("mi", Namespace::MathMl),
    ] {
        assert!(
            matches!(doc.node(first(&doc,tag)).kind, Kind::Element { namespace, .. } if namespace == expected)
        );
    }
    check_tree(&doc);
}

#[test]
fn malformed_text_and_incomplete_quoted_tag() {
    let doc = parse("<p>2 < 3 & 4 > 1</p><div title='bad").unwrap();
    assert_eq!(doc.text_content(doc.body()), "2 < 3 & 4 > 1");
    assert_eq!(doc.by_tag("div").count(), 0);
}

#[test]
fn handles_repeated_structural_tags() {
    let doc = parse("<html lang=en><body class=a><body class=b id=x><html dir=ltr>").unwrap();
    assert_eq!(doc.node(doc.body()).attribute("class"), Some("a"));
    assert_eq!(doc.get_element_by_id("x"), Some(doc.body()));
    assert_eq!(doc.node(doc.html()).attribute("dir"), Some("ltr"));
    assert_eq!(doc.by_tag("body").count(), 1);
    check_tree(&doc);
}

#[test]
fn rejects_excessive_depth_attributes_and_input_size() {
    assert_eq!(
        parse(&"<section>".repeat(700)).unwrap_err(),
        ParseError::Depth
    );
    let attrs = (0..1050).map(|i| format!(" a{i}")).collect::<String>();
    assert_eq!(
        parse(&format!("<p{attrs}>")).unwrap_err(),
        ParseError::Attributes
    );
    assert_eq!(
        parse(&"a".repeat(browser_dom::MAX_HTML_BYTES + 1)).unwrap_err(),
        ParseError::InputSize
    );
}

#[test]
fn malformed_inputs_keep_all_nodes_reachable() {
    let fragments = [
        "<",
        ">",
        "\0",
        ">",
        "/>",
        "বাংলা",
        "<!--",
        "--->",
        "</",
        "x",
        "'",
        "=",
        "α",
        "&",
        "\"",
        "&#xA0;",
        "<title>",
        "</title>",
        "<p>",
        "<ul>",
        "<li>",
        "</p>",
        "<table>",
        "<tr>",
        "<td>",
        "</table>",
        "<svg>",
        "<html>",
        "<body>",
        "<script>",
        "</script>",
    ];
    let mut state = 150525u32;
    for _ in 0..1500 {
        let mut input = String::new();
        for _ in 0..48 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            input.push_str(fragments[state as usize % fragments.len()]);
        }
        check_tree(&parse(&input).unwrap());
    }
}
