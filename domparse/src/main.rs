//! Inspect HTML from a saved file or standard input.
#![forbid(unsafe_code)]
use browser_dom::{Document, Kind, MAX_HTML_BYTES, Namespace, ParseOptions};

use std::{
    borrow::Cow,
    env,
    error::Error,
    ffi::OsString,
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::PathBuf,
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const HELP: &str = "\
domparse — inspect a local HTML document

  domparse --file examples/demo.html
  domparse --file examples/demo.html --tree
  domparse --file examples/demo.html --links
  domparse - --json

Choose --file PATH or - for standard input.
The default view gives a short summary. --tree previews nested nodes.
--references lists raw resource and navigation attributes in JSON.
--links lists href values. --json writes the full DOM as UTF-8 JSON.
--html produces normalized markup. --text gives body text content.
--errors reports the first 100 parser diagnostics and the total count.
--fragment TAG parses inner HTML. Use svg:svg or math:math for foreign roots.
--encoding LABEL supplies the transport charset. A byte order mark wins.
--fallback LABEL sets a default charset for unlabelled documents.
--scripting treats noscript as raw text. No JavaScript runs.
--shadow-roots extracts declarative shadow roots for document inspection.
--srcdoc parses a document as iframe srcdoc content.";

enum Source {
    File(PathBuf),
    Stdin,
}

#[derive(Clone, Copy)]
enum View {
    Summary,
    Tree,
    Links,
    References,
    Json,
    Html,
    Text,
    Errors,
}

struct Job {
    input: Source,
    view: View,
    options: ParseOptions,
    encoding: Option<String>,
}

fn arguments(mut args: impl Iterator<Item = OsString>) -> Result<Option<Job>> {
    let mut options = ParseOptions::default();
    let mut encoding = None;
    let mut input = None;
    let mut format = None;
    while let Some(arg) = args.next() {
        let text = arg.to_str().ok_or("use valid Unicode arguments")?;
        match text {
            "--help" | "-h" => return Ok(None),
            "--encoding" if encoding.is_none() => {
                encoding = Some(
                    args.next()
                        .ok_or("missing encoding label")?
                        .into_string()
                        .map_err(|_| "invalid encoding label")?,
                )
            }
            "--fallback" if options.fallback_encoding.is_none() => {
                options.fallback_encoding = Some(
                    args.next()
                        .ok_or("missing fallback encoding")?
                        .into_string()
                        .map_err(|_| "invalid fallback label")?,
                );
            }
            "--fragment" if options.context.is_none() => {
                let context = args
                    .next()
                    .ok_or("missing fragment context")?
                    .into_string()
                    .map_err(|_| "invalid context")?;
                let (ns, name) = match context.split_once(':') {
                    Some(("svg", v)) => (Namespace::Svg, v),
                    Some(("math" | "mathml", v)) => (Namespace::MathMl, v),
                    Some(("html", v)) => (Namespace::Html, v),
                    _ => (Namespace::Html, context.as_str()),
                };
                options = options.in_context(ns, name);
            }
            "--scripting" => options.scripting = true,
            "--shadow-roots" => options.shadow_roots = true,
            "--srcdoc" => options.iframe_srcdoc = true,
            "--tree" | "--links" | "--references" | "--json" | "--text" | "--html" | "--errors" => {
                if format.is_some() {
                    return Err("choose just one output mode".into());
                }
                format = Some(match text {
                    "--tree" => View::Tree,
                    "--links" => View::Links,
                    "--references" => View::References,
                    "--text" => View::Text,
                    "--html" => View::Html,
                    "--errors" => View::Errors,
                    _ => View::Json,
                });
            }
            _ => {
                if input.is_some() {
                    return Err("supply a single input".into());
                }
                input = Some(match text {
                    "-" => Source::Stdin,
                    "--file" => Source::File(args.next().ok_or("missing file path")?.into()),
                    other if other.starts_with('-') => {
                        return Err("unknown option, use --help".into());
                    }
                    _ => {
                        return Err(
                            "use --file PATH for a saved HTML file or - for standard input".into(),
                        );
                    }
                });
            }
        }
    }
    if options.context.is_some() && (options.shadow_roots || options.iframe_srcdoc) {
        return Err("--fragment requires a context without --shadow-roots or --srcdoc".into());
    }
    if input.is_none()
        && (format.is_some()
            || encoding.is_some()
            || options.fallback_encoding.is_some()
            || options.context.is_some()
            || options.scripting
            || options.shadow_roots
            || options.iframe_srcdoc)
    {
        return Err("supply --file PATH or -".into());
    }
    Ok(input.map(|input| Job {
        input,
        view: format.unwrap_or(View::Summary),
        options,
        encoding,
    }))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("domparse: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let Some(Job {
        input,
        view,
        options,
        encoding,
    }) = arguments(env::args_os().skip(1))?
    else {
        println!("{HELP}");
        return Ok(());
    };
    let doc = match input {
        Source::File(path) => from_reader(File::open(path)?, &options, encoding.as_deref())?,
        Source::Stdin => from_reader(io::stdin().lock(), &options, encoding.as_deref())?,
    };
    let mut out = BufWriter::new(io::stdout().lock());
    match view {
        View::Summary => summary(&mut out, &doc)?,
        View::Tree => tree(&mut out, &doc)?,
        View::Links => {
            for (_, href) in doc.links() {
                writeln!(out, "{}", printable(href))?;
            }
        }
        View::References => {
            write!(out, "[")?;
            for (i, entry) in doc.references().enumerate() {
                if i != 0 {
                    write!(out, ",")?;
                }
                serde_json::to_writer(&mut out, &entry)?;
            }
            writeln!(out, "]")?;
        }
        View::Html => write!(out, "{}", doc.to_html())?,
        View::Text => write!(out, "{}", doc.text_content(doc.body()))?,
        View::Errors => {
            writeln!(out, "Parser diagnostics  {}", doc.error_count)?;
            if doc.decoding_errors {
                writeln!(out, "Input contained decoding errors")?;
            }
            for d in &doc.diagnostics {
                writeln!(out, "Line {}  {}", d.line, printable(&d.message))?;
            }
        }
        View::Json => {
            serde_json::to_writer(&mut out, &doc)?;
            writeln!(out)?;
        }
    }
    out.flush()?;
    Ok(())
}

fn from_reader(
    reader: impl Read,
    options: &ParseOptions,
    encoding: Option<&str>,
) -> Result<Document> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_HTML_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_HTML_BYTES {
        return Err(browser_dom::ParseError::InputSize.into());
    }
    Ok(options.parse_bytes(&bytes, encoding)?)
}

fn printable(text: &str) -> Cow<'_, str> {
    if text.chars().any(char::is_control) {
        Cow::Owned(text.replace(char::is_control, " "))
    } else {
        Cow::Borrowed(text)
    }
}

fn preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut value = chars.by_ref().take(90).collect::<String>();
    if chars.next().is_some() {
        value.push('…');
    }
    printable(&value).into_owned()
}

fn quoted_preview(text: &str) -> String {
    // Rust debug formatting escapes combining marks used in Bengali and other scripts.
    let escaped = preview(text).replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn summary(out: &mut impl Write, doc: &Document) -> io::Result<()> {
    writeln!(
        out,
        "Title     {}",
        preview(&doc.title().unwrap_or_else(|| "(untitled)".into()))
    )?;
    writeln!(out, "Encoding  {}", doc.encoding.unwrap_or("UTF-8"))?;
    writeln!(out, "Mode      {:?}", doc.mode)?;
    writeln!(out, "Nodes     {}", doc.len())?;
    writeln!(out, "Elements  {}", doc.elements().count())?;
    writeln!(out, "Links     {}", doc.links().count())?;
    for (name, label) in [("img", "Images"), ("form", "Forms"), ("script", "Scripts")] {
        writeln!(out, "{label:<10}{}", doc.by_tag(name).count())?;
    }
    Ok(())
}

fn tree(out: &mut impl Write, doc: &Document) -> io::Result<()> {
    let mut pending = vec![(doc.root(), 0usize, None)];
    while let Some((id, depth, shadow_mode)) = pending.pop() {
        let node = doc.node(id);
        let label = match &node.kind {
            Kind::Document if shadow_mode.is_some() => {
                format!("#shadow-root ({})", shadow_mode.unwrap_or_default())
            }
            Kind::Document if doc.is_fragment || id != doc.root() => "#document-fragment".into(),
            Kind::Document => "#document".into(),
            Kind::Doctype { name } => format!("<!doctype {}>", preview(name)),
            Kind::Comment { data } => format!("<!-- {} -->", preview(data)),
            Kind::Element {
                name, attributes, ..
            } => {
                let mut s = format!("<{}", preview(name));
                for (k, v) in attributes.iter().take(4) {
                    s.push_str(&format!(" {}={}", preview(k), quoted_preview(v)));
                }
                if attributes.len() > 4 {
                    s.push_str(" …");
                }
                s.push('>');
                s
            }
            Kind::Text { data } if data.trim().is_empty() => continue,
            Kind::Text { data } => {
                let parent = node.parent.and_then(|p| doc.node(p).tag_name());
                if matches!(parent, Some("script" | "style")) {
                    format!("#text ({} bytes)", data.len())
                } else {
                    format!("#text {}", quoted_preview(data.trim()))
                }
            }
        };
        writeln!(out, "{:indent$}{label}", "", indent = depth * 2)?;
        pending.extend(
            node.children
                .iter()
                .rev()
                .map(|&child| (child, depth + 1, None)),
        );
        if let Some(root) = doc.template_content(id) {
            pending.push((root, depth + 1, None));
        }
        if let Some(shadow) = doc.shadow_root(id) {
            pending.push((shadow.root, depth + 1, Some(shadow.mode.as_str())));
        }
    }
    Ok(())
}
