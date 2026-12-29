//! Reference discovery stays local. The caller decides which URLs to resolve
//! and which resources are eligible for loading.
use crate::{Document, Kind, Namespace, NodeId};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Reference<'a> {
    pub node: NodeId,
    pub tag: &'a str,
    pub attribute: &'static str,
    pub value: &'a str,
}

impl Document {
    pub fn base_href(&self) -> Option<&str> {
        self.by_tag("base").find_map(|id| {
            let n = self.node(id);
            if matches!(
                n.kind,
                Kind::Element {
                    namespace: Namespace::Html,
                    ..
                }
            ) {
                n.attribute("href")
            } else {
                None
            }
        })
    }

    /// Raw reference attributes in document order, including whole srcset
    /// lists. A reference is not an instruction to perform a request.
    pub fn references(&self) -> impl Iterator<Item = Reference<'_>> + '_ {
        self.elements().flat_map(|id| {
            let n = self.node(id);
            let Kind::Element {
                name, namespace, ..
            } = &n.kind
            else {
                unreachable!()
            };
            let keys: &'static [&str] = match (namespace, name.as_str()) {
                (Namespace::Html, "a" | "area") => &["href", "ping"],
                (Namespace::Html, "link") => &["href", "imagesrcset"],
                (Namespace::Html, "base") => &["href"],
                (Namespace::Html, "img" | "source") => &["src", "srcset"],
                (Namespace::Html, "video") => &["src", "poster"],
                (Namespace::Html, "audio" | "script" | "iframe" | "frame" | "embed" | "track") => {
                    &["src"]
                }
                (Namespace::Html, "object") => &["data"],
                (Namespace::Html, "form") => &["action"],
                (Namespace::Html, "input") => &["src", "formaction"],
                (Namespace::Html, "button") => &["formaction"],
                (Namespace::Html, "blockquote" | "q" | "del" | "ins") => &["cite"],
                (Namespace::Svg, _) => &["href", "xlink:href"],
                (Namespace::MathMl, _) => &["href", "xlink:href"],
                _ => &[],
            };
            keys.iter().filter_map(move |&attribute| {
                n.attribute(attribute).map(|value| Reference {
                    node: id,
                    tag: name,
                    attribute,
                    value,
                })
            })
        })
    }
    pub fn links(&self) -> impl Iterator<Item = (NodeId, &str)> + '_ {
        self.elements().filter_map(|id| {
            let n = self.node(id);
            let v = match &n.kind {
                Kind::Element {
                    name,
                    namespace: Namespace::Html,
                    ..
                } if matches!(name.as_str(), "a" | "area") => n.attribute("href"),
                Kind::Element {
                    name,
                    namespace: Namespace::Svg,
                    ..
                } if name == "a" => n.attribute("href").or_else(|| n.attribute("xlink:href")),
                _ => None,
            };
            v.map(|url| (id, url))
        })
    }
}
