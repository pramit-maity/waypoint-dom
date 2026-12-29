//! Iterative HTML serialization. This preserves active markup and is not a sanitizer.
use crate::{Document, Kind, Namespace, NodeId};

fn void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}
fn raw(name: &str, scripting: bool) -> bool {
    matches!(
        name,
        "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext"
    ) || (name == "noscript" && scripting)
}

fn escape(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

fn quoted_id(out: &mut String, id: &str) {
    let q = if id.contains('"') { '\'' } else { '"' };
    out.push(' ');
    out.push(q);
    out.push_str(id);
    out.push(q);
}

impl Document {
    /// Serialize an entire document or fragment, with normalized quotes and tags.
    pub fn to_html(&self) -> String {
        self.outer_html(self.root())
    }

    pub fn inner_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        for &child in &self.node(self.template_content(id).unwrap_or(id)).children {
            self.serialize_into(child, &mut out);
        }
        out
    }
    pub fn outer_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.serialize_into(id, &mut out);
        out
    }
    fn serialize_into(&self, start: NodeId, out: &mut String) {
        let mut stack = vec![(start, false)];
        while let Some((id, close)) = stack.pop() {
            let node = self.node(id);
            match &node.kind {
                Kind::Document => {}
                Kind::Doctype { name } => {
                    out.push_str("<!DOCTYPE ");
                    out.push_str(name);
                    if !self.public_id.is_empty() {
                        out.push_str(" PUBLIC");
                        quoted_id(out, &self.public_id);
                    } else if !self.system_id.is_empty() {
                        out.push_str(" SYSTEM");
                    }
                    if !self.system_id.is_empty() {
                        quoted_id(out, &self.system_id);
                    }
                    out.push('>');
                }
                Kind::Comment { data } => {
                    out.push_str("<!--");
                    out.push_str(data);
                    out.push_str("-->");
                }
                Kind::Text { data } => {
                    let raw_parent=node.parent.is_some_and(|p|match &self.node(p).kind {
                        Kind::Element{name,namespace:Namespace::Html,..}=>raw(name,self.scripting),
                        Kind::Document if p==self.root()=>matches!(&self.context,Some((Namespace::Html,name)) if raw(name,self.scripting)),
                        _=>false,
                    });
                    if raw_parent {
                        out.push_str(data)
                    } else {
                        escape(out, data, false)
                    }
                }
                Kind::Element {
                    name,
                    namespace,
                    attributes,
                } => {
                    if close {
                        out.push_str("</");
                        out.push_str(name);
                        out.push('>');
                        continue;
                    }
                    out.push('<');
                    out.push_str(name);
                    for (k, v) in attributes {
                        out.push(' ');
                        out.push_str(k);
                        out.push_str("=\"");
                        escape(out, v, true);
                        out.push('"');
                    }
                    out.push('>');
                    if *namespace == Namespace::Html && void(name) {
                        continue;
                    }
                    stack.push((id, true));
                }
            }
            let source = self.template_content(id).unwrap_or(id);
            stack.extend(self.node(source).children.iter().rev().map(|&n| (n, false)));
        }
    }
}
