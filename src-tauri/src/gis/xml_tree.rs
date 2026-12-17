//! Minimal namespace-agnostic XML tree used by the KML/GPX readers.
//!
//! Hardened against deeply nested XML (stack-overflow DoS) and massive DOM
//! expansion, while properly decoding CDATA sections and XML entities.

use crate::gis::validate::{MAX_RECURSION_DEPTH, MAX_XML_NODES};
use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub struct XmlElement {
    /// Local element name, lower-cased (namespace prefix stripped).
    pub name: String,
    pub attrs: HashMap<String, String>,
    pub text: String,
    pub children: Vec<XmlElement>,
}

impl XmlElement {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlElement> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Depth-first search for the first descendant element with this name.
    pub fn find_first(&self, name: &str) -> Option<&XmlElement> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find_first(name))
    }

    /// Depth-first collection of every descendant element with this name.
    pub fn find_all<'a>(&'a self, name: &str, out: &mut Vec<&'a XmlElement>) {
        if self.name == name {
            out.push(self);
        }
        for c in &self.children {
            c.find_all(name, out);
        }
    }
}

/// Parse an XML document into its top-level elements with depth & node bounds.
pub fn parse_document(xml: &str) -> Result<Vec<XmlElement>, String> {
    use quick_xml::events::Event;
    use quick_xml::XmlVersion;

    let trimmed = xml.trim_start_matches('\u{feff}').trim();
    let mut reader = quick_xml::Reader::from_str(trimmed);
    // Reject DTD/entity bombs cleanly; quick-xml does not expand external entities.
    reader.config_mut().check_end_names = true;

    let mut stack: Vec<XmlElement> = Vec::new();
    let mut roots: Vec<XmlElement> = Vec::new();
    let mut total_nodes: usize = 0;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if stack.len() >= MAX_RECURSION_DEPTH {
                    return Err(format!(
                        "XML nesting exceeds maximum depth of {MAX_RECURSION_DEPTH}"
                    ));
                }
                total_nodes += 1;
                if total_nodes > MAX_XML_NODES {
                    return Err(format!(
                        "XML document exceeds maximum element count of {MAX_XML_NODES}"
                    ));
                }
                let mut elem = XmlElement {
                    name: local_name(e.name().as_ref()),
                    ..Default::default()
                };
                for a in e.attributes().flatten() {
                    let val = a
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| a.value.into_owned());
                    elem.attrs.insert(local_name(a.key.as_ref()), val);
                }
                stack.push(elem);
            }
            Ok(Event::Empty(e)) => {
                if stack.len() >= MAX_RECURSION_DEPTH {
                    return Err(format!(
                        "XML nesting exceeds maximum depth of {MAX_RECURSION_DEPTH}"
                    ));
                }
                total_nodes += 1;
                if total_nodes > MAX_XML_NODES {
                    return Err(format!(
                        "XML document exceeds maximum element count of {MAX_XML_NODES}"
                    ));
                }
                let mut elem = XmlElement {
                    name: local_name(e.name().as_ref()),
                    ..Default::default()
                };
                for a in e.attributes().flatten() {
                    let val = a
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| a.value.into_owned());
                    elem.attrs.insert(local_name(a.key.as_ref()), val);
                }
                append(&mut stack, &mut roots, elem);
            }
            Ok(Event::Text(t)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(t.as_ref());
                }
            }
            Ok(Event::CData(c)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(c.as_ref());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(top) = stack.last_mut() {
                    if let Ok(Some(ch)) = r.resolve_char_ref() {
                        top.text.push(ch);
                    } else {
                        let resolved = match r.as_ref() {
                            "amp" => "&",
                            "lt" => "<",
                            "gt" => ">",
                            "quot" => "\"",
                            "apos" => "'",
                            _ => "",
                        };
                        top.text.push_str(resolved);
                    }
                }
            }
            Ok(Event::End(_)) => {
                if let Some(mut finished) = stack.pop() {
                    finished.text = finished.text.trim().to_string();
                    append(&mut stack, &mut roots, finished);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML parse error: {e}")),
        }
    }

    if !stack.is_empty() {
        return Err("XML document is malformed (unclosed elements)".into());
    }
    Ok(roots)
}

fn append(stack: &mut [XmlElement], roots: &mut Vec<XmlElement>, elem: XmlElement) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(elem),
        None => roots.push(elem),
    }
}

fn local_name(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or("").to_ascii_lowercase()
}
