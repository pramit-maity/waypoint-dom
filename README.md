![Waypoint HTML and DOM · component 02 · 0.5.0 · HTML bytes → Tree builder → DOM nodes](media/route.svg)

[Waypoint Browser](https://github.com/pramit-maity/waypoint-browser)  ·  [Where this fits](https://github.com/pramit-maity/waypoint-browser/tree/main/components/browser-dom-v2)  ·  [Source](dom/src/builder.rs)  ·  [Why Rust](#why-rust)  ·  [Try it](#try-it)  ·  [Contribute](CONTRIBUTING.md)  ·  [License](LICENSE)

# HTML and DOM

**Turn HTML into a navigable document tree.** Consider a table with a missing closing tag. The tree builder has to decide where the next cell belongs before any layout can happen. Waypoint uses this tree to read the title, collect inline styles and serialize markup for display.

## Why Rust

**How do links between nodes survive a growing document?**

HTML repair can move a node after the parser has already created it. [The builder](dom/src/builder.rs) keeps nodes together in a vector and refers to them with `NodeId`. A vector can move in memory as it grows, while an index still identifies the same slot.

After parsing, [`Document`](dom/src/lib.rs) lends out read-only node references. The borrow checker ties each reference to the lifetime of its document. Callers can use `try_node` when a slot might be missing.

### Why it matters

Code that extracts the page title, links or inline styles can inspect the same tree without copying it. A reader cannot accidentally retain a borrowed node after its document goes away.

## Try it

From this repository’s root, use Rust 1.100.1 with Cargo and the platform build tools. The first build needs registry access.

```sh
cargo run --locked -p domparse -- --file examples/advanced.html --tree --shadow-roots
```

Follow the repaired nesting in the example, then replace `--tree --shadow-roots` with `--errors` to see where recovery began.

Run the library tests with `cargo test --locked -p browser-dom`.

## Limits in 0.5.0

The desktop bridge rejects documents above 60,000 nodes or nesting deeper than 256 levels. JavaScript edits its own document in the runtime and sends a snapshot back. These two representations can briefly disagree.

## Read the code

Start with [`dom/src/builder.rs`](dom/src/builder.rs) and [`dom/src/serialize.rs`](dom/src/serialize.rs). The [original component guide](COMPONENT.md) preserves earlier examples and verification notes. Its references to bundled executables and previous version numbers describe the earlier distribution. This repository contains source.

## Contributing

Contributions are welcome. Add a short malformed HTML fixture that triggers tree repair. Assert the final order of the nodes and the serialized HTML.

[Contribution guide](CONTRIBUTING.md) · [Report an issue](https://github.com/pramit-maity/waypoint-dom/issues) · [License](LICENSE)

**[Waypoint Community License 1.0](LICENSE)** · You can build, modify, contribute and share original Waypoint code for free with credit. Identify your changes and keep the license. Selling copies or including them in a paid product requires separate written permission. You may only claim authorship of your own work. This is a source-available license. Separate licenses continue to govern third-party material.

See this component in the [Waypoint 0.5.0 source tree](https://github.com/pramit-maity/waypoint-browser/tree/main/components/browser-dom-v2).

[← Network loader](https://github.com/pramit-maity/waypoint-loader)  ·  [All twelve components](https://github.com/pramit-maity/waypoint-browser#components)  ·  [CSS engine →](https://github.com/pramit-maity/waypoint-css)
