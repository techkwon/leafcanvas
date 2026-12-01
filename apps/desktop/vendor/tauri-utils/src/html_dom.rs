// All rights reserved. Independent DOM adapter for Tauri's build-time HTML hooks.
// The HTML algorithm and escaping are provided by MIT/Apache html5ever.
#![allow(missing_docs)]
use html5ever::{
    Attribute,
    interface::{
        QualName,
        tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
    },
    ns, parse_document,
    serialize::{HtmlSerializer, SerializeOpts, Serializer},
    tendril::{StrTendril, TendrilSink},
};
use std::{
    borrow::Cow,
    cell::RefCell,
    rc::{Rc, Weak},
};

pub type Handle = Rc<Node>;
pub struct Node {
    name: QualName,
    kind: Kind,
    attrs: RefCell<Vec<Attribute>>,
    children: RefCell<Vec<Handle>>,
    parent: RefCell<Weak<Node>>,
    template: Option<Handle>,
    integration: bool,
}
enum Kind {
    Document,
    Element,
    Text(RefCell<StrTendril>),
    Comment(StrTendril),
    Doctype(StrTendril),
    Pi(StrTendril, StrTendril),
}
impl Node {
    fn new(kind: Kind) -> Handle {
        Rc::new(Self {
            name: QualName::new(None, ns!(), "".into()),
            kind,
            attrs: RefCell::new(vec![]),
            children: RefCell::new(vec![]),
            parent: RefCell::new(Weak::new()),
            template: None,
            integration: false,
        })
    }
    pub fn element(tag: &str) -> Handle {
        Self::make_element(
            QualName::new(None, ns!(html), tag.into()),
            vec![],
            ElementFlags::default(),
        )
    }
    fn make_element(name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        Rc::new(Self {
            name,
            kind: Kind::Element,
            attrs: RefCell::new(attrs),
            children: RefCell::new(vec![]),
            parent: RefCell::new(Weak::new()),
            template: flags.template.then(|| Self::new(Kind::Document)),
            integration: flags.mathml_annotation_xml_integration_point,
        })
    }
    pub fn is_tag(&self, tag: &str) -> bool {
        matches!(self.kind, Kind::Element)
            && self.name.ns == ns!(html)
            && self.name.local.as_ref() == tag
    }
    pub fn attr(&self, key: &str) -> Option<String> {
        self.attrs
            .borrow()
            .iter()
            .find(|a| a.name.ns == ns!() && a.name.local.as_ref() == key)
            .map(|a| a.value.to_string())
    }
    pub fn set_attr(&self, key: &str, value: &str) {
        let mut attrs = self.attrs.borrow_mut();
        if let Some(attr) = attrs
            .iter_mut()
            .find(|a| a.name.ns == ns!() && a.name.local.as_ref() == key)
        {
            attr.value = value.into();
        } else {
            attrs.push(Attribute {
                name: QualName::new(None, ns!(), key.into()),
                value: value.into(),
            });
        }
    }
    #[cfg(feature = "isolation")]
    pub fn remove_attr(&self, key: &str) {
        self.attrs
            .borrow_mut()
            .retain(|a| !(a.name.ns == ns!() && a.name.local.as_ref() == key));
    }
    pub fn text(&self) -> String {
        match &self.kind {
            Kind::Text(t) => t.borrow().to_string(),
            _ => self.children.borrow().iter().map(|c| c.text()).collect(),
        }
    }
    pub fn set_text(self: &Rc<Self>, text: &str) {
        for child in self.children.borrow_mut().drain(..) {
            *child.parent.borrow_mut() = Weak::new();
        }
        self.append(Self::new(Kind::Text(RefCell::new(text.into()))));
    }
    fn detach(self: &Rc<Self>) {
        let parent = self.parent.borrow_mut().upgrade();
        if let Some(parent) = parent {
            parent
                .children
                .borrow_mut()
                .retain(|c| !Rc::ptr_eq(c, self));
        }
        *self.parent.borrow_mut() = Weak::new();
    }
    pub fn append(self: &Rc<Self>, child: Handle) {
        child.detach();
        *child.parent.borrow_mut() = Rc::downgrade(self);
        self.children.borrow_mut().push(child);
    }
    pub fn prepend(self: &Rc<Self>, child: Handle) {
        child.detach();
        *child.parent.borrow_mut() = Rc::downgrade(self);
        self.children.borrow_mut().insert(0, child);
    }
    fn insert(self: &Rc<Self>, child: NodeOrText<Handle>, before: Option<&Handle>) {
        let index = before
            .and_then(|b| self.children.borrow().iter().position(|c| Rc::ptr_eq(c, b)))
            .unwrap_or(self.children.borrow().len());
        let child = match child {
            NodeOrText::AppendNode(n) => n,
            NodeOrText::AppendText(t) => {
                let children = self.children.borrow();
                if let Some(Kind::Text(previous)) = index
                    .checked_sub(1)
                    .and_then(|i| children.get(i))
                    .map(|node| &node.kind)
                {
                    previous.borrow_mut().push_tendril(&t);
                    return;
                }
                drop(children);
                Self::new(Kind::Text(RefCell::new(t)))
            }
        };
        child.detach();
        // Recompute after detaching: adoption-agency moves may shift the index.
        let index = before
            .and_then(|b| self.children.borrow().iter().position(|c| Rc::ptr_eq(c, b)))
            .unwrap_or(self.children.borrow().len());
        *child.parent.borrow_mut() = Rc::downgrade(self);
        self.children.borrow_mut().insert(index, child);
    }
    fn write<S: Serializer>(&self, ser: &mut S) -> std::io::Result<()> {
        match &self.kind {
            Kind::Document => {}
            Kind::Element => {
                let attrs = self.attrs.borrow();
                ser.start_elem(
                    self.name.clone(),
                    attrs.iter().map(|a| (&a.name, a.value.as_ref())),
                )?;
            }
            Kind::Text(t) => return ser.write_text(&t.borrow()),
            Kind::Comment(t) => return ser.write_comment(t),
            Kind::Doctype(t) => return ser.write_doctype(t),
            Kind::Pi(target, data) => return ser.write_processing_instruction(target, data),
        }
        let root = self.template.as_deref().unwrap_or(self);
        for child in root.children.borrow().iter() {
            child.write(ser)?;
        }
        if matches!(self.kind, Kind::Element) {
            ser.end_elem(self.name.clone())?;
        }
        Ok(())
    }
}
/// Build-time document. Supports only the selector required by tauri-codegen.
pub struct Document {
    root: Handle,
}
impl Document {
    pub fn select(&self, selector: &str) -> Vec<Handle> {
        // Do not silently skip CSP hashing if an upstream caller adds a selector.
        assert_eq!(
            selector, "script:not(:empty)",
            "unsupported Tauri build selector"
        );
        self.elements("script")
            .into_iter()
            .filter(|n| !n.children.borrow().is_empty())
            .collect()
    }
    pub fn elements(&self, tag: &str) -> Vec<Handle> {
        fn walk(node: &Handle, tag: &str, found: &mut Vec<Handle>) {
            if node.is_tag(tag) {
                found.push(node.clone());
            }
            // Template contents are inert, not document descendants.
            for child in node.children.borrow().iter() {
                walk(child, tag, found);
            }
        }
        let mut found = vec![];
        walk(&self.root, tag, &mut found);
        found
    }
    pub fn head(&self) -> Handle {
        if let Some(head) = self.elements("head").into_iter().next() {
            return head;
        }
        let head = Node::element("head");
        let parent = self
            .elements("html")
            .into_iter()
            .next()
            .unwrap_or_else(|| self.root.clone());
        parent.prepend(head.clone());
        head
    }
    pub fn parse(html: String) -> Self {
        parse_document(Sink(Node::new(Kind::Document)), Default::default()).one(html)
    }
    pub fn serialize(&self) -> Vec<u8> {
        let mut bytes = vec![];
        let mut serializer = HtmlSerializer::new(&mut bytes, SerializeOpts::default());
        // Vec<u8> writes cannot fail; never emit an incomplete CSP document.
        self.root
            .write(&mut serializer)
            .expect("HTML serialization to memory failed");
        bytes
    }
}
struct Sink(Handle);
impl TreeSink for Sink {
    type Handle = Handle;
    type Output = Document;
    type ElemName<'a> = &'a QualName;
    fn finish(self) -> Document {
        Document { root: self.0 }
    }
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn get_document(&self) -> Handle {
        self.0.clone()
    }
    fn elem_name<'a>(&'a self, node: &'a Handle) -> &'a QualName {
        &node.name
    }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        Node::make_element(name, attrs, flags)
    }
    fn create_comment(&self, text: StrTendril) -> Handle {
        Node::new(Kind::Comment(text))
    }
    fn create_pi(&self, target: StrTendril, data: StrTendril) -> Handle {
        Node::new(Kind::Pi(target, data))
    }
    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        parent.insert(child, None);
    }
    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        previous: &Handle,
        child: NodeOrText<Handle>,
    ) {
        if element.parent.borrow().upgrade().is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(previous, child);
        }
    }
    fn append_doctype_to_document(&self, name: StrTendril, _: StrTendril, _: StrTendril) {
        self.0.append(Node::new(Kind::Doctype(name)));
    }
    fn get_template_contents(&self, node: &Handle) -> Handle {
        node.template
            .clone()
            .expect("HTML template contents required")
    }
    fn same_node(&self, a: &Handle, b: &Handle) -> bool {
        Rc::ptr_eq(a, b)
    }
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let parent = sibling.parent.borrow().upgrade();
        if let Some(parent) = parent {
            parent.insert(child, Some(sibling));
        }
    }
    fn add_attrs_if_missing(&self, node: &Handle, attrs: Vec<Attribute>) {
        let mut existing = node.attrs.borrow_mut();
        for attr in attrs {
            if !existing.iter().any(|a| a.name == attr.name) {
                existing.push(attr);
            }
        }
    }
    fn remove_from_parent(&self, node: &Handle) {
        node.detach();
    }
    fn reparent_children(&self, node: &Handle, parent: &Handle) {
        let children = std::mem::take(&mut *node.children.borrow_mut());
        for child in children {
            parent.append(child);
        }
    }
    fn is_mathml_annotation_xml_integration_point(&self, node: &Handle) -> bool {
        node.integration
    }
}
