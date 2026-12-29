![Waypoint HTML and DOM · component 02 · 0.5.0 · HTML bytes → Tree builder → DOM nodes](media/route.svg)

[Waypoint Browser](https://github.com/pramit-maity/waypoint-browser)  ·  [Where this fits](https://github.com/pramit-maity/waypoint-browser/tree/v0.5.0/components/browser-dom-v2)  ·  [Source](dom/src/builder.rs)  ·  [Try it](#try-it)

# HTML and DOM

**Turn HTML into a navigable document tree.** Consider a table with a missing closing tag. The tree builder has to decide where the next cell belongs before any layout can happen. Waypoint uses this tree to read the title, collect inline styles and serialize markup for display.

## Try it

From this repository’s root, use Rust 1.100.1 with Cargo and the platform build tools. The first build needs registry access.

```sh
cargo run --locked -p domparse -- --file examples/advanced.html --tree --shadow-roots
```

Follow the repaired nesting in the example, then replace `--tree --shadow-roots` with `--errors` to see where recovery began.

Run the library tests with `cargo test --locked -p browser-dom`.

## Why Rust here

The builder can mutate the tree during parsing, then expose a read-only document for traversal. Rust borrows let several readers inspect a node without copying the whole document.

## Limits in 0.5.0

The desktop bridge rejects documents above 60,000 nodes or nesting deeper than 256 levels. JavaScript edits its own document in the runtime and sends a snapshot back. These two representations can briefly disagree.

## Read the code

Start with [`dom/src/builder.rs`](dom/src/builder.rs) and [`dom/src/serialize.rs`](dom/src/serialize.rs). The [original component guide](COMPONENT.md) preserves earlier examples and verification notes. Its references to bundled executables and previous version numbers describe the earlier distribution. This repository contains source.

**AI-assisted development** · Waypoint used AI assistance for implementation, integration and documentation. This component is the `v0.5.0` snapshot of the matching folder in the browser repository.

[← Network loader](https://github.com/pramit-maity/waypoint-loader)  ·  [All twelve components](https://github.com/pramit-maity/waypoint-browser#components)  ·  [CSS engine →](https://github.com/pramit-maity/waypoint-css)
