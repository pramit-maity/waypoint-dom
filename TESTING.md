# Compatibility checks for 0.2.0

The Windows x64 build uses Rust 1.100.1 with the GNU toolchain. Application code is Rust. Both first-party crates forbid unsafe Rust. The dependency tree includes third-party Rust code that can use unsafe operations and system APIs. There is no bundled browser engine, C parser, TLS backend or networking component in this project.

## Verification scope

The two Linux x64 runs use debug and optimized builds. The release checks use the files extracted from the delivery archive. For repeatable tests use the Cargo commands in `README.md`.

| Check | Coverage per run |
| --- | --- |
| HTML trees | 1,792 cases in 57 files, run in each applicable scripting mode for 3,549 expected tree comparisons |
| HTML tokenization | 7,028 supported initial-state configurations, each checked both as a whole stream and one Unicode scalar at a time |
| Encoding | 82 byte sequences, with Windows-1252 configured as the fixture suite's default |
| Additional parser regressions | Includes 1,500 malformed document inputs and 2,000 randomized document and fragment inputs with parent, reachability and cycle checks |
| CLI | File and stdin parity, UTF-8 JSON, encodings, fragments, inert markup, links, references, errors and argument validation |

The tests check the emitted tokens and constructed trees, including namespaced attributes, template contents, comments and doctypes. They do not compare exact parse error codes or source positions. Four extra tokenizer fixtures contain lone UTF-16 surrogates, which cannot be represented in a Rust string. The byte-level regression tests instead verify that the four inputs yield U+FFFD and a decoding error flag in both little- and big-endian UTF-16. XML coercion tests and four tree cases requiring JavaScript execution are outside the static HTML scope.

## External checks

These checks used separate local tools and captured responses, which are excluded from the archive.

- The earlier comparison suite matched 52 of 52 reference DOMs from Python html5lib. It includes a combined case for all 2,231 named character reference spellings.
- Fifteen HTML responses were saved separately using the existing loader. The test ran both default parsing and scripting-mode parsing with shadow extraction. It checked titles, bodies, node reachability, parent links, normalized HTML output and reparsing. It did not compare rendered pages or run website scripts.
- The sites were example.com, rust-lang.org, the Rust book, the Wikipedia portal and its Web browser article, python.org, the Python documentation, MDN, W3C, Mozilla, Google, GitHub, YouTube, Microsoft and Apple. These checks cover specific downloaded responses only.
- The executable and Windows tests were cross-compiled and the executable's PE architecture and imports were inspected. No Windows runtime was available. Wine failed to initialize in the test environment.

## Implementation and test provenance

The DOM, Rust API and CLI are local project code. The HTML parser uses a bundled copy of [html5ever 0.40.1](https://crates.io/crates/html5ever/0.40.1). Its library source and licenses are in `dom/vendor/html5ever`. The package manifest omits upstream examples, benches and development-only targets. Local changes ignore input tags in select fragments, compare declarative shadow mode keywords without ASCII case sensitivity and expose the in-progress attribute count for limit checks. Rust formatting has also been applied. Byte decoding uses `encoding_rs`.

The test data comes from [html5lib-tests at revision 9329e64](https://github.com/html5lib/html5lib-tests/tree/9329e64694e7835d0dcff9811e22856ef6ad16f9). The original license and authors are in `dom/tests/html5lib`. The included Rust tests read the fixtures directly, without a network connection. The snapshot is a regression suite and does not cover the entire HTML living standard.
