//! A small XML tree; names lose their namespace prefix.

use crate::error::{InteropError, InteropResult};
use quick_xml::events::{BytesStart, Event};

#[derive(Debug, Default)]
pub(crate) struct Node {
    pub name: String,
    attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn num(&self, name: &str) -> Option<f64> {
        self.attr(name)?.trim().parse().ok()
    }

    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Descendants with a name, in document order.
    pub fn find<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        for c in &self.children {
            if c.name == name {
                out.push(c);
            }
            c.find(name, out);
        }
    }

    pub fn descendants(&self, name: &str) -> Vec<&Node> {
        let mut out = Vec::new();
        self.find(name, &mut out);
        out
    }
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or_default().to_string()
}

fn start(e: &BytesStart) -> InteropResult<Node> {
    let mut node = Node { name: local(e.name().as_ref()), ..Default::default() };
    for a in e.attributes() {
        let a = a?;
        let value = a.unescape_value().map(|v| v.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
        node.attrs.push((local(a.key.as_ref()), value));
    }
    Ok(node)
}

/// The document element. A document that ends early is an error.
pub(crate) fn parse(text: &str) -> InteropResult<Node> {
    let mut reader = quick_xml::Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut stack = vec![Node::default()];
    loop {
        match reader.read_event()? {
            Event::Start(e) => stack.push(start(&e)?),
            Event::Empty(e) => {
                let node = start(&e)?;
                stack.last_mut().unwrap().children.push(node);
            }
            Event::End(_) => {
                let node = stack.pop().unwrap();
                stack.last_mut().ok_or_else(|| InteropError::InvalidGeometry("unbalanced XML".into()))?.children.push(node);
            }
            Event::Text(t) => {
                let top = stack.last_mut().unwrap();
                match t.unescape() {
                    Ok(s) => top.text.push_str(&s),
                    Err(_) => top.text.push_str(&String::from_utf8_lossy(&t)),
                }
            }
            Event::CData(t) => stack.last_mut().unwrap().text.push_str(&String::from_utf8_lossy(&t)),
            Event::Eof => break,
            _ => {}
        }
    }
    let root = stack.pop().unwrap();
    if !stack.is_empty() {
        return Err(InteropError::MissingElement(format!("the file ends inside <{}>", root.name)));
    }
    root.children.into_iter().next().ok_or_else(|| InteropError::MissingElement("document element".into()))
}
