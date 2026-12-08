//! A tiny XML DOM. Office documents are small enough to load whole, and walking a tree keeps the
//! importers readable. Element names keep their prefix ("w:p"); helpers match on the local name.

use crate::{Error, Result};
use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Clone, Debug)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

pub fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

impl Element {
    pub fn local(&self) -> &str {
        local(&self.name)
    }
    pub fn is(&self, local_name: &str) -> bool {
        self.local() == local_name
    }

    /// Attribute by full name ("w:val") or, failing that, by local name ("val").
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .or_else(|| {
                let l = local(name);
                self.attrs.iter().find(|(k, _)| local(k) == l)
            })
            .map(|(_, v)| v.as_str())
    }
    pub fn attr_f32(&self, name: &str) -> Option<f32> {
        self.attr(name).and_then(|v| v.trim().parse().ok())
    }
    pub fn attr_f64(&self, name: &str) -> Option<f64> {
        self.attr(name).and_then(|v| v.trim().parse().ok())
    }
    pub fn attr_i64(&self, name: &str) -> Option<i64> {
        self.attr(name).and_then(|v| v.trim().parse::<f64>().ok()).map(|v| v as i64)
    }
    /// OOXML boolean: absent element value means true ("<w:b/>"), "0"/"false"/"off" mean false.
    pub fn attr_bool(&self, name: &str) -> Option<bool> {
        self.attr(name).map(|v| !matches!(v, "0" | "false" | "off" | "none"))
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| if let Node::Element(e) = n { Some(e) } else { None })
    }
    pub fn children_named<'a>(&'a self, local_name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.elements().filter(move |e| e.is(local_name))
    }
    pub fn child(&self, local_name: &str) -> Option<&Element> {
        self.elements().find(|e| e.is(local_name))
    }
    /// Follows a path of local names: `el.path(&["spPr", "xfrm", "off"])`.
    pub fn path(&self, path: &[&str]) -> Option<&Element> {
        let mut cur = self;
        for p in path {
            cur = cur.child(p)?;
        }
        Some(cur)
    }
    /// First descendant (depth first) with this local name.
    pub fn find(&self, local_name: &str) -> Option<&Element> {
        for e in self.elements() {
            if e.is(local_name) {
                return Some(e);
            }
            if let Some(f) = e.find(local_name) {
                return Some(f);
            }
        }
        None
    }
    /// All descendants with this local name.
    pub fn find_all<'a>(&'a self, local_name: &str, out: &mut Vec<&'a Element>) {
        for e in self.elements() {
            if e.is(local_name) {
                out.push(e);
            } else {
                e.find_all(local_name, out);
            }
        }
    }
    /// Concatenated text of this element and its descendants.
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }
    fn collect_text(&self, s: &mut String) {
        for n in &self.children {
            match n {
                Node::Text(t) => s.push_str(t),
                Node::Element(e) => e.collect_text(s),
            }
        }
    }
}

pub fn parse(src: &str) -> Result<Element> {
    let mut reader = Reader::from_str(src);
    let cfg = reader.config_mut();
    cfg.trim_text(false);
    cfg.check_end_names = false;
    let mut stack: Vec<Element> = vec![Element { name: "#root".into(), ..Default::default() }];
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                stack.push(start(&e)?);
            }
            Ok(Event::Empty(e)) => {
                let el = start(&e)?;
                stack.last_mut().unwrap().children.push(Node::Element(el));
            }
            Ok(Event::End(_)) => {
                if stack.len() > 1 {
                    let el = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(Node::Element(el));
                }
            }
            Ok(Event::Text(t)) => {
                let raw = String::from_utf8_lossy(t.as_ref()).into_owned();
                let s = unescape(&raw);
                if !s.is_empty() {
                    push_text(stack.last_mut().unwrap(), s);
                }
            }
            Ok(Event::CData(t)) => {
                let s = String::from_utf8_lossy(t.as_ref()).into_owned();
                push_text(stack.last_mut().unwrap(), s);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(Error::Xml(e.to_string())),
        }
    }
    while stack.len() > 1 {
        let el = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(Node::Element(el));
    }
    let root = stack.pop().unwrap();
    root.children
        .into_iter()
        .find_map(|n| if let Node::Element(e) = n { Some(e) } else { None })
        .ok_or_else(|| Error::Xml("empty document".into()))
}

fn push_text(el: &mut Element, s: String) {
    if let Some(Node::Text(prev)) = el.children.last_mut() {
        prev.push_str(&s);
    } else {
        el.children.push(Node::Text(s));
    }
}

fn start(e: &quick_xml::events::BytesStart) -> Result<Element> {
    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
    let mut attrs = Vec::new();
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(|e| Error::Xml(e.to_string()))?;
        let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
        let v = unescape(&String::from_utf8_lossy(&a.value));
        attrs.push((k, v));
    }
    Ok(Element { name, attrs, children: vec![] })
}

/// Decodes the five XML entities and numeric character references.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(end) = rest.find(';') {
            let ent = &rest[1..end];
            let rep = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = rep {
                out.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // characters not allowed in XML 1.0
            '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' => {}
            c => o.push(c),
        }
    }
    o
}

/// A minimal streaming XML writer.
#[derive(Default)]
pub struct XmlWriter {
    pub out: String,
    stack: Vec<String>,
    open: bool,
}

impl XmlWriter {
    pub fn new() -> Self {
        XmlWriter { out: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"), stack: vec![], open: false }
    }
    fn close_start(&mut self) {
        if self.open {
            self.out.push('>');
            self.open = false;
        }
    }
    pub fn start(&mut self, name: &str, attrs: &[(&str, &str)]) -> &mut Self {
        self.close_start();
        self.out.push('<');
        self.out.push_str(name);
        for (k, v) in attrs {
            self.out.push(' ');
            self.out.push_str(k);
            self.out.push_str("=\"");
            self.out.push_str(&escape(v));
            self.out.push('"');
        }
        self.open = true;
        self.stack.push(name.to_string());
        self
    }
    pub fn attr(&mut self, k: &str, v: &str) -> &mut Self {
        debug_assert!(self.open);
        self.out.push(' ');
        self.out.push_str(k);
        self.out.push_str("=\"");
        self.out.push_str(&escape(v));
        self.out.push('"');
        self
    }
    pub fn empty(&mut self, name: &str, attrs: &[(&str, &str)]) -> &mut Self {
        self.start(name, attrs);
        self.stack.pop();
        self.out.push_str("/>");
        self.open = false;
        self
    }
    pub fn text(&mut self, t: &str) -> &mut Self {
        self.close_start();
        self.out.push_str(&escape(t));
        self
    }
    pub fn raw(&mut self, t: &str) -> &mut Self {
        self.close_start();
        self.out.push_str(t);
        self
    }
    pub fn end(&mut self) -> &mut Self {
        let name = self.stack.pop().expect("unbalanced XmlWriter::end");
        if self.open {
            self.out.push_str("/>");
            self.open = false;
        } else {
            self.out.push_str("</");
            self.out.push_str(&name);
            self.out.push('>');
        }
        self
    }
    /// `<name attrs>text</name>`
    pub fn elem(&mut self, name: &str, attrs: &[(&str, &str)], text: &str) -> &mut Self {
        self.start(name, attrs);
        self.text(text);
        self.end()
    }
    pub fn finish(mut self) -> String {
        while !self.stack.is_empty() {
            self.end();
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let x = parse(r#"<a:root xmlns:a="x"><a:p v="1">Hi &amp; <b>there</b></a:p><e/></a:root>"#).unwrap();
        assert_eq!(x.local(), "root");
        let p = x.child("p").unwrap();
        assert_eq!(p.attr("v"), Some("1"));
        assert_eq!(p.text(), "Hi & there");
        let mut w = XmlWriter::new();
        w.start("r", &[("a", "<1>")]).elem("t", &[], "x&y").empty("e", &[]).end();
        assert!(w.finish().ends_with("<r a=\"&lt;1&gt;\"><t>x&amp;y</t><e/></r>"));
    }
}
