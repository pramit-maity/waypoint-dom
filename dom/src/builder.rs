//! The parser handles tokenization and insertion modes. The sink owns all nodes,
//! including detached template trees, and converts provisional IDs to stable IDs.
use crate::*;
use html5ever::{
    Attribute, ParseOpts, QualName, ns, parse_document,
    tendril::{StrTendril, TendrilSink},
    tree_builder::{AppendNode, AppendText, ElementFlags, NodeOrText, QuirksMode, TreeSink},
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    mem,
};

pub(super) fn build(
    input: &str,
    options: &ParseOptions,
    discard_bom: bool,
) -> Result<Document, ParseError> {
    if input.len() > MAX_HTML_BYTES {
        return Err(ParseError::InputSize);
    }
    let mut settings = ParseOpts::default();
    // Strip exactly one leading marker. A marker after an input batch
    // boundary belongs to the content.
    settings.tokenizer.discard_bom = false;
    let input = if discard_bom {
        input.strip_prefix('\u{feff}').unwrap_or(input)
    } else {
        input
    };
    settings.tree_builder.scripting_enabled = options.scripting;
    settings.tree_builder.iframe_srcdoc = options.iframe_srcdoc;

    let sink = Sink::new(options);
    let mut parser = if let Some((ns, name)) = &options.context {
        if name.is_empty()
            || name
                .chars()
                .any(|c| c.is_ascii_whitespace() || matches!(c, '<' | '>' | '/' | '\0'))
        {
            return Err(ParseError::Context);
        }
        let namespace = match ns {
            Namespace::Html => ns!(html),
            Namespace::Svg => ns!(svg),
            Namespace::MathMl => ns!(mathml),
        };
        let local = if *ns == Namespace::Html {
            name.to_ascii_lowercase()
        } else {
            name.clone()
        };
        html5ever::parse_fragment(
            sink,
            settings,
            QualName::new(None, namespace, local.into()),
            vec![],
            options.scripting,
        )
    } else {
        parse_document(sink, settings)
    };

    // Check the sink between input batches, before parsing the entire file.
    let mut remaining = input;
    while !remaining.is_empty() {
        let end = remaining.floor_char_boundary(remaining.len().min(2048));
        let (batch, tail) = remaining.split_at(end);
        parser.process(batch.into());
        if parser.tokenizer.pending_attribute_count() > MAX_ATTRIBUTES {
            return Err(ParseError::Attributes);
        }
        if let Some(e) = parser.tokenizer.sink.sink.failure.get() {
            return Err(e);
        }
        remaining = tail;
    }
    parser.finish()
}

#[derive(Clone)]
struct Handle {
    id: NodeId,
    name: Option<QualName>,
    integration: bool,
}

impl Handle {
    fn plain(id: NodeId) -> Self {
        Self {
            id,
            name: None,
            integration: false,
        }
    }
}

struct Sink {
    doc: RefCell<Document>,
    line: Cell<u64>,
    failure: Cell<Option<ParseError>>,
    payload: Cell<usize>,
    shadow_roots: bool,
}

impl Sink {
    fn new(options: &ParseOptions) -> Self {
        let mut doc = Document {
            is_fragment: options.context.is_some(),
            context: options.context.clone(),
            scripting: options.scripting,
            mode: Mode::Standards,
            nodes: Vec::new(),
            templates: BTreeMap::new(),
            shadows: BTreeMap::new(),
            attribute_namespaces: BTreeMap::new(),
            public_id: String::new(),
            system_id: String::new(),
            diagnostics: Vec::new(),
            error_count: 0,
            encoding: None,
            decoding_errors: false,
        };
        doc.push(Kind::Document);
        Self {
            doc: RefCell::new(doc),
            line: Cell::new(1),
            failure: Cell::new(None),
            payload: Cell::new(0),
            shadow_roots: options.shadow_roots && options.context.is_none(),
        }
    }

    fn charge(&self, size: usize) -> bool {
        let bytes = self.payload.get().saturating_add(size);
        self.payload.set(bytes);
        if bytes > 64 * 1024 * 1024 {
            self.failure.set(Some(ParseError::Payload));
            false
        } else {
            true
        }
    }

    fn allocate(&self, doc: &mut Document, kind: Kind) -> NodeId {
        if doc.len() >= MAX_NODES {
            self.failure.set(Some(ParseError::NodeCount));
        }
        doc.push(kind)
    }

    fn attributes(&self, doc: &mut Document, id: NodeId, attrs: Vec<Attribute>) {
        if attrs.len() > MAX_ATTRIBUTES {
            self.failure.set(Some(ParseError::Attributes));
            return;
        }
        let Kind::Element { attributes, .. } = &mut doc.nodes[id.0].kind else {
            return;
        };
        for attr in attrs {
            let key = match attr.name.prefix {
                Some(p) => format!("{p}:{}", attr.name.local),
                None => attr.name.local.to_string(),
            };
            if attributes.contains_key(&key) {
                continue;
            }
            if attributes.len() >= MAX_ATTRIBUTES {
                self.failure.set(Some(ParseError::Attributes));
                break;
            }
            if !self.charge(32 + key.len() + attr.value.len()) {
                break;
            }
            if attr.name.ns != ns!() {
                doc.attribute_namespaces
                    .entry(id)
                    .or_default()
                    .insert(key.clone(), attr.name.ns.to_string());
            }
            attributes.insert(key, attr.value.to_string());
        }
    }

    fn place(&self, parent: NodeId, before: Option<NodeId>, item: NodeOrText<Handle>) {
        let mut doc = self.doc.borrow_mut();
        if let AppendNode(ref child) = item {
            if before == Some(child.id) {
                return;
            }
            doc.detach(child.id);
        }
        let children = &doc.node(parent).children;
        let pos = match before {
            None => children.len(),
            Some(id) => match children.iter().rposition(|&v| v == id) {
                Some(pos) => pos,
                None => {
                    self.failure.set(Some(ParseError::InvalidTree));
                    return;
                }
            },
        };
        let child = match item {
            AppendText(text) => {
                if text.is_empty() || !self.charge(text.len()) {
                    return;
                }
                if let Some(prev) = pos.checked_sub(1).map(|i| children[i])
                    && let Kind::Text { data } = &mut doc.nodes[prev.0].kind
                {
                    data.push_str(&text);
                    return;
                }
                self.allocate(
                    &mut doc,
                    Kind::Text {
                        data: text.to_string(),
                    },
                )
            }
            AppendNode(node) => {
                if node.name.is_some() {
                    let mut at = Some(parent);
                    let mut depth = 0;
                    while let Some(id) = at {
                        if id == node.id {
                            self.failure.set(Some(ParseError::InvalidTree));
                            return;
                        }
                        depth += 1;
                        if depth > MAX_DEPTH {
                            self.failure.set(Some(ParseError::Depth));
                            return;
                        }
                        at = doc.node(id).parent;
                    }
                }
                node.id
            }
        };
        doc.nodes[child.0].parent = Some(parent);
        doc.nodes[parent.0].children.insert(pos, child);
    }
}

impl TreeSink for Sink {
    type Handle = Handle;
    type Output = Result<Document, ParseError>;
    type ElemName<'a> = &'a QualName;

    fn finish(self) -> Self::Output {
        if let Some(e) = self.failure.get() {
            return Err(e);
        }
        let mut doc = self.doc.into_inner();
        if doc.is_fragment {
            // html5ever inserts a synthetic html element for the fragment algorithm.
            let html = doc.html();
            if html == doc.root() {
                return Err(ParseError::InvalidTree);
            }
            let children = mem::take(&mut doc.nodes[html.0].children);
            for &id in &children {
                doc.nodes[id.0].parent = Some(NodeId(0));
            }
            doc.nodes[0].children = children;
        }
        doc.fill_selected_content(self.payload.get())?;
        doc.compact()?;
        Ok(doc)
    }

    fn parse_error(&self, msg: Cow<'static, str>) {
        let mut doc = self.doc.borrow_mut();
        doc.error_count += 1;
        if doc.diagnostics.len() < 100 {
            doc.diagnostics.push(Diagnostic {
                line: self.line.get(),
                message: msg.chars().take(256).collect(),
            })
        }
    }
    fn set_current_line(&self, n: u64) {
        self.line.set(n);
    }
    fn get_document(&self) -> Handle {
        Handle::plain(NodeId(0))
    }
    fn elem_name<'a>(&'a self, target: &'a Handle) -> &'a QualName {
        target.name.as_ref().expect("element handle")
    }
    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        x.id == y.id
    }
    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.doc.borrow_mut().mode = match mode {
            QuirksMode::Quirks => Mode::Quirks,
            QuirksMode::LimitedQuirks => Mode::LimitedQuirks,
            QuirksMode::NoQuirks => Mode::Standards,
        };
    }
    fn get_template_contents(&self, target: &Handle) -> Handle {
        Handle::plain(self.doc.borrow().templates[&target.id])
    }
    fn is_mathml_annotation_xml_integration_point(&self, target: &Handle) -> bool {
        target.integration
    }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let mut doc = self.doc.borrow_mut();
        let namespace = match name.ns {
            ns!(svg) => Namespace::Svg,
            ns!(mathml) => Namespace::MathMl,
            _ => Namespace::Html,
        };
        let local = if self.charge(name.local.len()) {
            name.local.to_string()
        } else {
            String::new()
        };
        let id = self.allocate(
            &mut doc,
            Kind::Element {
                name: local,
                namespace,
                attributes: Attributes::new(),
            },
        );
        if flags.template {
            let fragment = self.allocate(&mut doc, Kind::Document);
            doc.templates.insert(id, fragment);
        }
        self.attributes(&mut doc, id, attrs);
        Handle {
            id,
            name: Some(name),
            integration: flags.mathml_annotation_xml_integration_point,
        }
    }
    fn create_comment(&self, text: StrTendril) -> Handle {
        self.charge(text.len());
        Handle::plain(self.allocate(
            &mut self.doc.borrow_mut(),
            Kind::Comment {
                data: text.to_string(),
            },
        ))
    }
    // HTML treats processing instruction syntax as a bogus comment.
    fn create_pi(&self, target: StrTendril, data: StrTendril) -> Handle {
        self.create_comment(format!("?{target} {data}?").into())
    }
    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        self.place(parent.id, None, child)
    }
    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let parent = self.doc.borrow().node(sibling.id).parent;
        if let Some(parent) = parent {
            self.place(parent, Some(sibling.id), child)
        }
    }
    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        previous: &Handle,
        child: NodeOrText<Handle>,
    ) {
        let parent = self.doc.borrow().node(element.id).parent;
        if let Some(parent) = parent {
            self.place(parent, Some(element.id), child)
        } else {
            self.append(previous, child)
        }
    }
    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        let mut doc = self.doc.borrow_mut();
        doc.public_id = public_id.to_string();
        doc.system_id = system_id.to_string();
        let id = self.allocate(
            &mut doc,
            Kind::Doctype {
                name: name.to_string(),
            },
        );
        doc.nodes[0].children.push(id);
        doc.nodes[id.0].parent = Some(NodeId(0));
    }
    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        self.attributes(&mut self.doc.borrow_mut(), target.id, attrs)
    }
    fn remove_from_parent(&self, target: &Handle) {
        self.doc.borrow_mut().detach(target.id)
    }
    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let mut doc = self.doc.borrow_mut();
        let children = mem::take(&mut doc.nodes[node.id.0].children);
        for &id in &children {
            doc.nodes[id.0].parent = Some(new_parent.id);
        }
        doc.nodes[new_parent.id.0].children.extend(children);
    }
    fn allow_declarative_shadow_roots(&self, _: &Handle) -> bool {
        self.shadow_roots
    }
    fn attach_declarative_shadow(&self, host: &Handle, template: &Handle, _: &[Attribute]) -> bool {
        let mut doc = self.doc.borrow_mut();
        let Some(name) = &host.name else { return false };
        if name.ns != ns!(html) || doc.shadows.contains_key(&host.id) {
            return false;
        }
        let local = &*name.local;
        if !matches!(
            local,
            "article"
                | "aside"
                | "blockquote"
                | "body"
                | "div"
                | "footer"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "header"
                | "main"
                | "nav"
                | "p"
                | "section"
                | "span"
        ) && (!local.contains('-')
            || matches!(
                local,
                "annotation-xml"
                    | "color-profile"
                    | "font-face"
                    | "font-face-src"
                    | "font-face-uri"
                    | "font-face-format"
                    | "font-face-name"
                    | "missing-glyph"
            ))
        {
            return false;
        }
        let t = doc.node(template.id);
        let shadow = ShadowRoot {
            root: doc.templates[&template.id],
            mode: t
                .attribute("shadowrootmode")
                .unwrap_or_default()
                .to_ascii_lowercase(),
            delegates_focus: t.attribute("shadowrootdelegatesfocus").is_some(),
            clonable: t.attribute("shadowrootclonable").is_some(),
            serializable: t.attribute("shadowrootserializable").is_some(),
        };
        doc.shadows.insert(host.id, shadow);
        true
    }
}

impl Document {
    fn push(&mut self, kind: Kind) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            kind,
            parent: None,
            children: Vec::new(),
        });
        id
    }
    fn detach(&mut self, id: NodeId) {
        if let Some(p) = self.nodes[id.0].parent.take() {
            let children = &mut self.nodes[p.0].children;
            if let Some(i) = children.iter().rposition(|&x| x == id) {
                children.remove(i);
            }
        }
    }

    // Resolve static single-select labels once all options have been parsed.
    fn fill_selected_content(&mut self, mut payload: usize) -> Result<(), ParseError> {
        if !self
            .nodes
            .iter()
            .any(|n| n.tag_name() == Some("selectedcontent"))
        {
            return Ok(());
        }
        for index in (0..self.len()).rev() {
            let select = NodeId(index);
            let n = self.node(select);
            if !matches!(&n.kind,Kind::Element{name, namespace:Namespace::Html,..} if name=="select")
                || n.attribute("multiple").is_some()
            {
                continue;
            }
            let auto = n
                .attribute("size")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(1)
                <= 1;
            let mut target = None;
            let mut chosen = None;
            let mut queue = vec![(select, false, false)];
            while let Some((id, group, disabled)) = queue.pop() {
                let n = self.node(id);
                let tag = match &n.kind {
                    Kind::Element {
                        namespace: Namespace::Html,
                        name,
                        ..
                    } => Some(name.as_str()),
                    _ => None,
                };
                let (group, disabled) = match tag {
                    Some("select") if id != select => continue,
                    Some("selectedcontent") => {
                        target.get_or_insert(id);
                        continue;
                    }
                    Some("datalist" | "hr") => continue,
                    Some("optgroup") if group => continue,
                    Some("optgroup") => (true, n.attribute("disabled").is_some()),
                    Some("option") => {
                        if n.attribute("selected").is_some()
                            || (auto
                                && chosen.is_none()
                                && !disabled
                                && n.attribute("disabled").is_none())
                        {
                            chosen = Some(id)
                        }
                        continue;
                    }
                    _ => (group, disabled),
                };
                queue.extend(n.children.iter().rev().map(|&v| (v, group, disabled)));
            }
            let (Some(target), Some(chosen)) = (target, chosen) else {
                continue;
            };
            let old = mem::take(&mut self.nodes[target.0].children);
            for id in old {
                self.nodes[id.0].parent = None;
            }
            let mut pending = vec![(chosen, target)];
            while let Some((from, to)) = pending.pop() {
                for child in self.node(from).children.clone() {
                    if self.len() >= MAX_NODES {
                        return Err(ParseError::NodeCount);
                    }
                    let kind = &self.node(child).kind;
                    payload += match kind {
                        Kind::Text { data } | Kind::Comment { data } => data.len(),
                        Kind::Element {
                            name, attributes, ..
                        } => {
                            name.len()
                                + attributes
                                    .iter()
                                    .map(|(k, v)| k.len() + v.len() + 32)
                                    .sum::<usize>()
                        }
                        _ => 0,
                    };
                    if payload > 64 * 1024 * 1024 {
                        return Err(ParseError::Payload);
                    }
                    let copy = self.push(kind.clone());
                    self.nodes[copy.0].parent = Some(to);
                    self.nodes[to.0].children.push(copy);
                    if let Some(names) = self.attribute_namespaces.get(&child).cloned() {
                        self.attribute_namespaces.insert(copy, names);
                    }
                    if let Some(content) = self.template_content(child) {
                        if self.len() >= MAX_NODES {
                            return Err(ParseError::NodeCount);
                        }
                        let fragment = self.push(Kind::Document);
                        self.templates.insert(copy, fragment);
                        pending.push((content, fragment));
                    }
                    pending.push((child, copy));
                }
            }
        }
        Ok(())
    }

    // Drop abandoned nodes after HTML error recovery. Follow fragment
    // ownership separately, leaving each fragment with a null parent.
    fn compact(&mut self) -> Result<(), ParseError> {
        let mut reachable = vec![false; self.len()];
        let mut stack = vec![(self.root(), 0usize)];
        while let Some((id, depth)) = stack.pop() {
            if mem::replace(&mut reachable[id.0], true) {
                return Err(ParseError::InvalidTree);
            }
            let n = self.node(id);
            let depth = depth + usize::from(n.tag_name().is_some());
            if depth > MAX_DEPTH {
                return Err(ParseError::Depth);
            }
            for &c in &n.children {
                if self.node(c).parent != Some(id) {
                    return Err(ParseError::InvalidTree);
                }
                stack.push((c, depth))
            }
            if let Some(root) = self.template_content(id) {
                stack.push((root, depth))
            }
            if let Some(shadow) = self.shadow_root(id) {
                stack.push((shadow.root, depth + 1))
            }
        }
        if reachable.iter().all(|&v| v) {
            return Ok(());
        }
        let mut remap = vec![NodeId(0); reachable.len()];
        let mut next = 0;
        for (i, &keep) in reachable.iter().enumerate() {
            if keep {
                remap[i] = NodeId(next);
                next += 1;
            }
        }
        let mut iter = reachable.iter();
        self.nodes.retain(|_| *iter.next().unwrap());
        for n in &mut self.nodes {
            n.parent = n.parent.map(|v| remap[v.0]);
            for c in &mut n.children {
                *c = remap[c.0]
            }
        }
        self.templates = mem::take(&mut self.templates)
            .into_iter()
            .filter(|(k, _)| reachable[k.0])
            .map(|(k, v)| (remap[k.0], remap[v.0]))
            .collect();
        self.shadows = mem::take(&mut self.shadows)
            .into_iter()
            .filter(|(k, _)| reachable[k.0])
            .map(|(k, mut v)| {
                v.root = remap[v.root.0];
                (remap[k.0], v)
            })
            .collect();
        self.attribute_namespaces = mem::take(&mut self.attribute_namespaces)
            .into_iter()
            .filter(|(k, _)| reachable[k.0])
            .map(|(k, v)| (remap[k.0], v))
            .collect();
        Ok(())
    }
}
