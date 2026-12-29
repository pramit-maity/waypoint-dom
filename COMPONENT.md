# Browser DOM 0.2.0

This standalone Rust component turns HTML documents, fragments and byte buffers into a read-only DOM. The archive includes `domparse.exe` for Windows x64, the reusable `dom` crate, the `domparse` command-line tool, examples and tests.

## Try it in PowerShell

Extract the ZIP, open the folder containing `domparse.exe` and run the following commands. The executable works without installing Cargo.

~~~powershell
.\domparse.exe --file .\examples\demo.html
.\domparse.exe --file .\examples\advanced.html --tree --shadow-roots
.\domparse.exe --file .\examples\advanced.html --references
.\domparse.exe --file .\examples\advanced.html --errors
'<td>A<td>B' | .\domparse.exe - --fragment table --html
~~~

The first file reports **A reading list** and two links. The second file deliberately contains overlapping formatting tags and text in a table. Check the tree and diagnostics to see how the parser recovers. The fragment example inserts a row and a table body around the two cells.

For a page you have already saved, replace the sample path with your own HTML file. Prefer a file for multilingual content since PowerShell versions differ in how they encode piped text. Input may be `--file PATH` or `-` for standard input. The tool reads only that input. It never contacts a URL, downloads referenced files, runs JavaScript, calculates CSS layout or paints pixels.

## Views

Choose at most one view. The default summary includes the title, encoding, document mode and element counts.

| Option | Output |
| --- | --- |
| `--tree` | Indented preview, including template fragments. Long values are shortened and script and style bodies are summarized. |
| `--json` | Full flat DOM with ordered child IDs, attribute namespaces, document mode, diagnostics and encoding information. |
| `--links` | Decoded anchor and area destinations, including SVG anchors. Relative links stay relative. |
| `--references` | JSON records of common reference attributes, including stylesheet links, image candidates and form targets. A `srcset` or `ping` list stays together. This view does not inspect CSS or script text. |
| `--text` | DOM text under the body or fragment. It includes script and style text there and does not account for visibility. |
| `--html` | Normalized UTF-8 HTML with explicit implied elements. Existing charset declarations are preserved. This is not a sanitizer or a lossless copy of the source. |
| `--errors` | Number of reported parsing issues and up to 100 messages with approximate line numbers. Valid recovery can still produce a useful tree. |

## Parsing options

- `--fragment table` parses markup in table context. Use `--fragment svg:svg` or `--fragment math:math` for a foreign namespace. The context wrapper stays outside the result.
- `--encoding windows-1252` specifies a transport charset. A byte order mark wins. For unlabelled files, the parser looks for an early meta declaration and can restart once for a later declaration. Without a declaration, valid UTF-8 stays UTF-8 and other input uses Windows-1252. `--fallback LABEL` overrides this fallback. The JSON field `decoding_errors` flags replacements made by the decoder.
- `--scripting` changes the parsing of `noscript` to match a scripting-enabled environment. Scripts remain inert in both modes.
- `--srcdoc` uses iframe document parsing rules. `--shadow-roots` extracts declarative shadow trees on supported hosts. Both options are for complete documents. The default preserves shadow templates as ordinary templates.
- Shadow trees are visible in `--tree` and `--json`, including closed roots for developer inspection. Normal queries and HTML serialization follow the light DOM. The parser does not implement slot distribution, live custom elements or a JavaScript DOM.

## Use the library independently

Copy the entire `dom` folder, including `dom/vendor/html5ever`, next to your application's Cargo.toml. Add this dependency.

~~~toml
[dependencies]
browser-dom = { path = "dom" }
~~~

~~~rust
fn main() -> Result<(), browser_dom::ParseError> {
    let page = b"<!doctype html><title>Books</title><p id='intro'>Hello <b>world</b>";
    let doc = browser_dom::parse_bytes(page, Some("utf-8"))?;
    if let Some(id) = doc.get_element_by_id("intro") {
        assert_eq!(doc.text_content(id), "Hello world");
        println!("{}", doc.inner_html(id));
    }
    let rows = browser_dom::parse_fragment("<td>A<td>B", "table")?;
    assert_eq!(rows.by_tag("td").count(), 2);
    Ok(())
}
~~~

Use `parse(&str)` for decoded text or `parse_bytes(bytes, charset)` for raw bytes. Supply a charset label such as `utf-8`, not a full Content-Type value. For advanced settings construct `ParseOptions` and use `parse` or `parse_bytes`. The loader and CSS engine remain separate projects. You can pass bytes directly to this API when integrating a browser later.

### Working with node IDs

The DOM stores nodes in a flat arena. A `NodeId` belongs to its originating document. Walk `node(id).children` or `subtree(id)` for tree order. Raw numeric IDs reflect allocation and can differ from document order after malformed markup is repaired.

- `html()`, `head()` and `body()` locate structural nodes. The body can be a legacy frameset. Missing structural nodes in a fragment fall back to the fragment root.
- `elements()`, `by_tag()`, `by_class()`, `get_element_by_id()`, `ancestors()`, `title()` and `text_content()` inspect the tree. `node(id).attribute("href")` reads an attribute. Use `attribute_namespace` for qualified attributes.
- `template_content(host)` and `shadow_root(host)` expose separate fragment roots. They have no normal parent. In JSON the `templates` map links a host ID to a content ID, and `shadows` maps a host to shadow metadata. Both maps are omitted when empty. Fragment roots share the `document` node kind. `len()` includes nodes in those trees.
- `links()`, `base_href()` and `references()` expose raw markup values for a future browser to resolve and validate. `to_html()`, `outer_html(id)` and `inner_html(id)` serialize normalized markup.

### Limits and integration notes

The parser caps input and decoded UTF-8 at 16 MiB each, provisional nodes at 250,000, element depth at 512 and unique attributes per element at 1,024. It also tracks a 64 MiB budget for expanded text, names and attribute data. These are parser limits, not an operating-system memory cap. Limit failures return a `ParseError` instead of a partial DOM.

This version targets static HTML. XML, XHTML served as XML, script-driven document writes, browser navigation and live DOM mutations require other components. SVG and MathML are supported inside HTML. A passing test suite cannot guarantee identical behavior on every page.

## Build and verify

Use stable Rust with Cargo. Windows source builds need a linker and Windows SDK. The first build can download locked dependencies. The bundled executable was cross-compiled for Windows x64. Runtime tests were performed on Linux. See `TESTING.md` for scope, dependencies and test data.

~~~powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked -- --nocapture
cargo test --workspace --release --locked -- --nocapture
cargo build --release --locked -p domparse
~~~
