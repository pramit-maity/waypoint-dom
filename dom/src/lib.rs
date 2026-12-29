//! Parse HTML into a flat arena. Node IDs remain stable for the lifetime of a document.
//!
//! ```
//! let document = browser_dom::parse("<p id=hello>Hello <b>world</b></p>")?;
//! let paragraph = document.get_element_by_id("hello").unwrap();
//! assert_eq!(document.text_content(paragraph), "Hello world");
//! # Ok::<(), browser_dom::ParseError>(())
//! ```

#![forbid(unsafe_code)]
mod builder;
mod decode;
mod references;
mod serialize;
pub use decode::parse_bytes;
pub use references::Reference;

use serde::Serialize;
use std::collections::BTreeMap;
use thiserror::Error;

pub const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;
const MAX_NODES: usize = 250_000;
const MAX_DEPTH: usize = 512;
const MAX_ATTRIBUTES: usize = 1024;

#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("HTML exceeds the {MAX_HTML_BYTES}-byte parser limit")]
    InputSize,
    #[error("document exceeds the {MAX_NODES}-node limit")]
    NodeCount,
    #[error("element nesting exceeds the depth limit of {MAX_DEPTH}")]
    Depth,
    #[error("tag exceeds the limit of {MAX_ATTRIBUTES} attributes")]
    Attributes,
    #[error("invalid fragment context")]
    Context,
    #[error("unsupported character encoding")]
    Encoding,
    #[error("expanded DOM payload exceeds 64 MiB")]
    Payload,
    #[error("inconsistent parser tree")]
    InvalidTree,
}

pub fn parse(input: &str) -> Result<Document, ParseError> {
    ParseOptions::default().parse(input)
}

/// Parse the content of an HTML element. Use ParseOptions for SVG and MathML.
pub fn parse_fragment(input: &str, context: &str) -> Result<Document, ParseError> {
    ParseOptions::default()
        .in_context(Namespace::Html, context)
        .parse(input)
}

#[derive(Clone, Debug, Default)]
pub struct ParseOptions {
    /// Controls noscript parsing only. Scripts never execute.
    pub scripting: bool,
    pub iframe_srcdoc: bool,
    /// Optional charset used only when no other source declares one.
    pub fallback_encoding: Option<String>,
    /// Opt in to extracting declarative shadow roots on eligible hosts.
    pub shadow_roots: bool,
    pub context: Option<(Namespace, String)>,
}

impl ParseOptions {
    pub fn in_context(mut self, namespace: Namespace, name: &str) -> Self {
        self.context = Some((
            namespace,
            if namespace == Namespace::Html {
                name.to_ascii_lowercase()
            } else {
                name.to_owned()
            },
        ));
        self
    }

    pub fn parse(&self, input: &str) -> Result<Document, ParseError> {
        builder::build(input, self, true)
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u64,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Standards,
    LimitedQuirks,
    Quirks,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShadowRoot {
    pub root: NodeId,
    pub mode: String,
    pub delegates_focus: bool,
    pub clonable: bool,
    pub serializable: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
#[serde(transparent)]
pub struct NodeId(usize);

impl NodeId {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Namespace {
    Html,
    Svg,
    MathMl,
}

pub type Attributes = BTreeMap<String, String>;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    Document,
    Doctype {
        name: String,
    },
    Comment {
        data: String,
    },
    Text {
        data: String,
    },
    Element {
        name: String,
        namespace: Namespace,
        attributes: Attributes,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    #[serde(flatten)]
    pub kind: Kind,
}

impl Node {
    pub fn tag_name(&self) -> Option<&str> {
        match &self.kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn attribute(&self, key: &str) -> Option<&str> {
        let Kind::Element {
            namespace,
            attributes,
            ..
        } = &self.kind
        else {
            return None;
        };
        let value = if *namespace == Namespace::Html && key.bytes().any(|c| c.is_ascii_uppercase())
        {
            attributes.get(&key.to_ascii_lowercase())
        } else {
            attributes.get(key)
        };
        value.map(String::as_str)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    nodes: Vec<Node>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    templates: BTreeMap<NodeId, NodeId>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    shadows: BTreeMap<NodeId, ShadowRoot>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    attribute_namespaces: BTreeMap<NodeId, BTreeMap<String, String>>,
    pub mode: Mode,
    pub is_fragment: bool,
    pub scripting: bool,
    pub public_id: String,
    pub system_id: String,
    pub error_count: usize,
    pub diagnostics: Vec<Diagnostic>,
    pub encoding: Option<&'static str>,
    pub decoding_errors: bool,
    #[serde(skip)]
    context: Option<(Namespace, String)>,
}

impl Document {
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    fn structural(&self, parent: NodeId, tags: &[&str]) -> Option<NodeId> {
        self.node(parent).children.iter().copied().find(|&i|
            matches!(&self.node(i).kind,Kind::Element{name,namespace:Namespace::Html,..} if tags.contains(&name.as_str())))
    }

    /// Full documents have an html element. Fragments return their root.
    pub fn html(&self) -> NodeId {
        self.structural(self.root(), &["html"])
            .unwrap_or(self.root())
    }
    pub fn head(&self) -> NodeId {
        self.structural(self.html(), &["head"])
            .unwrap_or(self.root())
    }
    /// Returns the frameset on legacy frameset pages, or the fragment root if absent.
    pub fn body(&self) -> NodeId {
        self.structural(self.html(), &["body", "frameset"])
            .unwrap_or(self.root())
    }
    pub fn template_content(&self, host: NodeId) -> Option<NodeId> {
        self.templates.get(&host).copied()
    }
    pub fn shadow_root(&self, host: NodeId) -> Option<&ShadowRoot> {
        self.shadows.get(&host)
    }
    pub fn attribute_namespace(&self, node: NodeId, qualified: &str) -> Option<&str> {
        self.attribute_namespaces
            .get(&node)?
            .get(qualified)
            .map(String::as_str)
    }
    pub fn by_class<'a>(&'a self, class: &'a str) -> impl Iterator<Item = NodeId> + 'a {
        self.elements().filter(move |&id| {
            self.node(id)
                .attribute("class")
                .is_some_and(|s| s.split_ascii_whitespace().any(|v| v == class))
        })
    }
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.node(id).parent, |&p| self.node(p).parent)
    }
    pub fn try_node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Use IDs obtained from this document.
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0]
    }

    /// Depth-first traversal in document order, including the starting node.
    pub fn subtree(&self, start: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut pending = vec![start];
        std::iter::from_fn(move || {
            let next = pending.pop()?;
            pending.extend(self.node(next).children.iter().rev().copied());
            Some(next)
        })
    }

    pub fn elements(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.subtree(self.root())
            .filter(|&id| self.node(id).tag_name().is_some())
    }

    pub fn by_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = NodeId> + 'a {
        self.elements().filter(move |&id| {
            self.node(id)
                .tag_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(tag))
        })
    }

    pub fn get_element_by_id(&self, value: &str) -> Option<NodeId> {
        if value.is_empty() {
            return None;
        }
        self.elements()
            .find(|&id| self.node(id).attribute("id") == Some(value))
    }

    pub fn text_content(&self, start: NodeId) -> String {
        let mut content = String::new();
        for id in self.subtree(start) {
            if let Kind::Text { data } = &self.node(id).kind {
                content.push_str(data);
            }
        }
        content
    }

    pub fn title(&self) -> Option<String> {
        let id = self.by_tag("title").find(|&id| {
            matches!(
                self.node(id).kind,
                Kind::Element {
                    namespace: Namespace::Html,
                    ..
                }
            )
        })?;
        Some(
            self.text_content(id)
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        )
    }
}
