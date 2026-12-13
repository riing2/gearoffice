// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Hardened, high-throughput, namespace-aware streaming XML 1.0 lexer.
//!
//! Provenance: VERIFIED INDEPENDENT (W3C XML 1.0 + Namespaces in XML 1.0 state machine
//! authored from scratch over `std::io::BufRead`).
//!
//! Key guarantees:
//! - Slice-level delimiter scanning (no per-byte `consume(1)` inner loop).
//! - Full namespace prefix-to-URI scope stack (`xmlns` & `xmlns:prefix`), preventing
//!   extension local-name collisions (e.g. `<ext:row>` vs SpreadsheetML `<row>`).
//! - Strict UTF-8 validation (never silently corrupts bytes via `from_utf8_lossy`).
//! - Enforces [`SecurityLimits`] on token size, nesting depth, and attribute count.
//! - Rejects duplicate attributes, unclosed tags, mismatched end tags, and unexpected EOF.
//! - Preserves exact `raw: Vec<u8>` bytes for verbatim lossless XML patching.

use std::collections::HashSet;
use std::io::BufRead;

use crate::error::PackageError;
use crate::limits::SecurityLimits;

/// Well-known OOXML SpreadsheetML, WordprocessingML, PresentationML, and OPC namespace URIs.
pub const NS_SPREADSHEETML_TRANSITIONAL: &str =
    "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const NS_SPREADSHEETML_STRICT: &str =
    "http://purl.oclc.org/ooxml/spreadsheetml/main";
pub const NS_WORDPROCESSINGML_TRANSITIONAL: &str =
    "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const NS_WORDPROCESSINGML_STRICT: &str =
    "http://purl.oclc.org/ooxml/wordprocessingml/main";
pub const NS_PRESENTATIONML_TRANSITIONAL: &str =
    "http://schemas.openxmlformats.org/presentationml/2006/main";
pub const NS_PRESENTATIONML_STRICT: &str =
    "http://purl.oclc.org/ooxml/presentationml/main";
pub const NS_OPC_CONTENT_TYPES: &str =
    "http://schemas.openxmlformats.org/package/2006/content-types";
pub const NS_OPC_RELATIONSHIPS: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships";

pub fn is_spreadsheetml_ns(uri: Option<&str>) -> bool {
    matches!(
        uri,
        Some(NS_SPREADSHEETML_TRANSITIONAL) | Some(NS_SPREADSHEETML_STRICT)
    )
}

/// A parsed XML attribute with raw qualified name and unescaped value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlAttr {
    pub name: String,
    pub value: String,
}

impl XmlAttr {
    pub fn local_name(&self) -> &str {
        local_name_str(&self.name)
    }
}

/// Streaming XML event emitted by [`XmlStreamReader`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XmlEvent {
    Start {
        qname: String,
        namespace_uri: Option<String>,
        attrs: Vec<XmlAttr>,
        raw: Vec<u8>,
    },
    Empty {
        qname: String,
        namespace_uri: Option<String>,
        attrs: Vec<XmlAttr>,
        raw: Vec<u8>,
    },
    End {
        qname: String,
        namespace_uri: Option<String>,
        raw: Vec<u8>,
    },
    Text {
        raw: Vec<u8>,
    },
    CData {
        content: String,
        raw: Vec<u8>,
    },
    Raw(Vec<u8>),
    Eof,
}

pub fn local_name_str(qname: &str) -> &str {
    match qname.rfind(':') {
        Some(pos) => &qname[pos + 1..],
        None => qname,
    }
}

pub fn tag_prefix_str(qname: &str) -> Option<&str> {
    qname.rfind(':').map(|pos| &qname[..pos])
}

/// Decodes XML 1.0 predefined entities and numeric character references (`&#...;`, `&#x...;`).
pub fn unescape_xml_entities(input: &str) -> Result<String, PackageError> {
    if !input.contains('&') {
        return Ok(input.to_string());
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let Some(semi_rel) = input[i + 1..].find(';') else {
                return Err(PackageError::Xml(
                    "Unterminated XML entity reference".to_string(),
                ));
            };
            let entity = &input[i + 1..i + 1 + semi_rel];
            let ch = match entity {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    let cp = u32::from_str_radix(&entity[2..], 16).map_err(|_| {
                        PackageError::Xml(format!("Invalid hex character reference '&{entity};'"))
                    })?;
                    char::from_u32(cp).ok_or_else(|| {
                        PackageError::Xml(format!("Invalid Unicode scalar '&{entity};'"))
                    })?
                }
                _ if entity.starts_with('#') => {
                    let cp = entity[1..].parse::<u32>().map_err(|_| {
                        PackageError::Xml(format!("Invalid decimal character reference '&{entity};'"))
                    })?;
                    char::from_u32(cp).ok_or_else(|| {
                        PackageError::Xml(format!("Invalid Unicode scalar '&{entity};'"))
                    })?
                }
                _ => {
                    return Err(PackageError::Xml(format!(
                        "Unsupported/external XML entity '&{entity};'"
                    )))
                }
            };
            out.push(ch);
            i += 1 + semi_rel + 1;
        } else {
            let next_amp = input[i..].find('&').map(|p| i + p).unwrap_or(bytes.len());
            out.push_str(&input[i..next_amp]);
            i = next_amp;
        }
    }
    Ok(out)
}

pub fn escape_xml_text(s: &str) -> String {
    if !s.bytes().any(|b| b == b'&' || b == b'<' || b == b'>') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn escape_xml_attr(s: &str) -> String {
    if !s
        .bytes()
        .any(|b| b == b'&' || b == b'<' || b == b'>' || b == b'"')
    {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Clone, Debug)]
struct ScopeFrame {
    qname: String,
    namespace_uri: Option<String>,
    /// Bindings added at this element: `(prefix_or_empty_for_default, uri)`.
    bindings: Vec<(String, String)>,
}

/// Hardened namespace-aware streaming XML reader over any `R: BufRead`.
pub struct XmlStreamReader<R: BufRead> {
    reader: R,
    limits: SecurityLimits,
    pending_lt: bool,
    eof: bool,
    seen_root: bool,
    scopes: Vec<ScopeFrame>,
}

impl<R: BufRead> XmlStreamReader<R> {
    pub fn new(reader: R) -> Self {
        Self::with_limits(reader, SecurityLimits::default())
    }

    pub fn with_limits(reader: R, limits: SecurityLimits) -> Self {
        Self {
            reader,
            limits,
            pending_lt: false,
            eof: false,
            seen_root: false,
            scopes: Vec::with_capacity(16),
        }
    }

    fn resolve_prefix(&self, prefix: &str, local_bindings: &[(String, String)]) -> Option<String> {
        if prefix == "xml" {
            return Some("http://www.w3.org/XML/1998/namespace".to_string());
        }
        for (p, uri) in local_bindings.iter().rev() {
            if p == prefix {
                return (!uri.is_empty()).then(|| uri.clone());
            }
        }
        for frame in self.scopes.iter().rev() {
            for (p, uri) in frame.bindings.iter().rev() {
                if p == prefix {
                    return (!uri.is_empty()).then(|| uri.clone());
                }
            }
        }
        None
    }

    fn read_byte(&mut self) -> Result<Option<u8>, PackageError> {
        let buf = self.reader.fill_buf()?;
        if buf.is_empty() {
            self.eof = true;
            return Ok(None);
        }
        let b = buf[0];
        self.reader.consume(1);
        Ok(Some(b))
    }

    /// Slice-level scan until `delim` (exclusive), enforcing `max_xml_token_bytes`.
    fn read_until_byte(&mut self, delim: u8, out: &mut Vec<u8>) -> Result<bool, PackageError> {
        loop {
            let buf = self.reader.fill_buf()?;
            if buf.is_empty() {
                self.eof = true;
                return Ok(false);
            }
            if let Some(pos) = buf.iter().position(|&b| b == delim) {
                if out.len().saturating_add(pos) > self.limits.max_xml_token_bytes {
                    return Err(PackageError::SecurityLimit(format!(
                        "XML token exceeds {} byte limit",
                        self.limits.max_xml_token_bytes
                    )));
                }
                out.extend_from_slice(&buf[..pos]);
                self.reader.consume(pos + 1);
                return Ok(true);
            } else {
                let n = buf.len();
                if out.len().saturating_add(n) > self.limits.max_xml_token_bytes {
                    return Err(PackageError::SecurityLimit(format!(
                        "XML token exceeds {} byte limit",
                        self.limits.max_xml_token_bytes
                    )));
                }
                out.extend_from_slice(buf);
                self.reader.consume(n);
            }
        }
    }

    /// Slice-level tag scanner reading until an unquoted `'>'`.
    fn read_tag_body(&mut self, raw: &mut Vec<u8>) -> Result<(), PackageError> {
        let mut quote: Option<u8> = None;
        loop {
            let buf = self.reader.fill_buf()?;
            if buf.is_empty() {
                self.eof = true;
                return Err(PackageError::Xml("Unexpected EOF inside XML tag".to_string()));
            }
            let mut consumed = 0usize;
            let mut done = false;
            if let Some(q) = quote {
                if let Some(pos) = buf.iter().position(|&b| b == q) {
                    consumed = pos + 1;
                    quote = None;
                } else {
                    consumed = buf.len();
                }
            } else {
                for (idx, &b) in buf.iter().enumerate() {
                    if b == b'"' || b == b'\'' {
                        quote = Some(b);
                        consumed = idx + 1;
                        break;
                    } else if b == b'>' {
                        consumed = idx + 1;
                        done = true;
                        break;
                    }
                }
                if consumed == 0 {
                    consumed = buf.len();
                }
            }
            if raw.len().saturating_add(consumed) > self.limits.max_xml_token_bytes {
                return Err(PackageError::SecurityLimit(format!(
                    "XML tag exceeds {} byte limit",
                    self.limits.max_xml_token_bytes
                )));
            }
            raw.extend_from_slice(&buf[..consumed]);
            self.reader.consume(consumed);
            if done {
                return Ok(());
            }
        }
    }

    fn read_until_suffix(&mut self, suffix: &[u8], out: &mut Vec<u8>) -> Result<(), PackageError> {
        let last_byte = *suffix.last().unwrap();
        while !out.ends_with(suffix) {
            if !self.read_until_byte(last_byte, out)? {
                return Err(PackageError::Xml(format!(
                    "Unexpected EOF before '{}'",
                    String::from_utf8_lossy(suffix)
                )));
            }
            out.push(last_byte);
        }
        Ok(())
    }

    /// Reads the next validated, namespace-resolved XML event.
    pub fn next_event(&mut self) -> Result<XmlEvent, PackageError> {
        if self.eof && !self.pending_lt {
            if let Some(unclosed) = self.scopes.last() {
                return Err(PackageError::Xml(format!(
                    "Unclosed XML tag '<{}>' at EOF",
                    unclosed.qname
                )));
            }
            return Ok(XmlEvent::Eof);
        }

        if !self.pending_lt {
            let mut text = Vec::new();
            let found_lt = self.read_until_byte(b'<', &mut text)?;
            if !text.is_empty() {
                // Strict UTF-8 check on text content
                std::str::from_utf8(&text)
                    .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in XML text: {e}")))?;
                if found_lt {
                    self.pending_lt = true;
                }
                return Ok(XmlEvent::Text { raw: text });
            }
            if !found_lt {
                if let Some(unclosed) = self.scopes.last() {
                    return Err(PackageError::Xml(format!(
                        "Unclosed XML tag '<{}>' at EOF",
                        unclosed.qname
                    )));
                }
                return Ok(XmlEvent::Eof);
            }
        } else {
            self.pending_lt = false;
        }

        let Some(first) = self.read_byte()? else {
            return Err(PackageError::Xml("Unexpected EOF after '<'".to_string()));
        };

        let mut raw = Vec::with_capacity(64);
        raw.push(b'<');
        raw.push(first);

        if first == b'?' {
            self.read_until_suffix(b"?>", &mut raw)?;
            return Ok(XmlEvent::Raw(raw));
        }

        if first == b'!' {
            let Some(b2) = self.read_byte()? else {
                return Err(PackageError::Xml("Unexpected EOF after '<!'".to_string()));
            };
            raw.push(b2);
            if b2 == b'-' {
                let Some(b3) = self.read_byte()? else {
                    return Err(PackageError::Xml("Unexpected EOF in comment".to_string()));
                };
                raw.push(b3);
                if b3 == b'-' {
                    self.read_until_suffix(b"-->", &mut raw)?;
                    return Ok(XmlEvent::Raw(raw));
                }
            } else if b2 == b'[' {
                for _ in 0..6 {
                    if let Some(bx) = self.read_byte()? {
                        raw.push(bx);
                    }
                }
                if raw.starts_with(b"<![CDATA[") {
                    self.read_until_suffix(b"]]>", &mut raw)?;
                    let inner = &raw[9..raw.len() - 3];
                    let content = std::str::from_utf8(inner)
                        .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in CDATA: {e}")))?
                        .to_string();
                    return Ok(XmlEvent::CData { content, raw });
                }
            }
            // Reject DTD ENTITY declarations (XXE defense)
            self.read_until_byte(b'>', &mut raw)?;
            raw.push(b'>');
            if raw.windows(6).any(|w| w.eq_ignore_ascii_case(b"ENTITY")) {
                return Err(PackageError::SecurityLimit(
                    "XML DTD ENTITY declarations are forbidden".to_string(),
                ));
            }
            return Ok(XmlEvent::Raw(raw));
        }

        if first == b'/' {
            self.read_until_byte(b'>', &mut raw)?;
            raw.push(b'>');
            let inner = std::str::from_utf8(&raw[2..raw.len() - 1])
                .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in end tag: {e}")))?
                .trim();
            let Some(frame) = self.scopes.pop() else {
                return Err(PackageError::Xml(format!(
                    "Unexpected closing tag '</{inner}>' with empty stack"
                )));
            };
            if frame.qname != inner {
                return Err(PackageError::Xml(format!(
                    "Mismatched closing tag: expected '</{}>', found '</{inner}>'",
                    frame.qname
                )));
            }
            return Ok(XmlEvent::End {
                qname: frame.qname,
                namespace_uri: frame.namespace_uri,
                raw,
            });
        }

        // Start or Empty tag
        self.read_tag_body(&mut raw)?;
        let is_empty = raw.len() >= 3 && raw[raw.len() - 2] == b'/';
        let inner_end = if is_empty { raw.len() - 2 } else { raw.len() - 1 };
        let inner = std::str::from_utf8(&raw[1..inner_end])
            .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in XML tag: {e}")))?;

        let (qname, attrs, bindings) = parse_tag_head(inner, self.limits.max_xml_attributes)?;
        let prefix = tag_prefix_str(&qname).unwrap_or("");
        let namespace_uri = self.resolve_prefix(prefix, &bindings);
        if !prefix.is_empty() && namespace_uri.is_none() {
            return Err(PackageError::Xml(format!(
                "Unbound XML namespace prefix '{prefix}' on '<{qname}>'"
            )));
        }

        self.seen_root = true;
        if is_empty {
            Ok(XmlEvent::Empty {
                qname,
                namespace_uri,
                attrs,
                raw,
            })
        } else {
            if self.scopes.len() >= self.limits.max_xml_depth {
                return Err(PackageError::SecurityLimit(format!(
                    "XML nesting depth exceeds limit ({})",
                    self.limits.max_xml_depth
                )));
            }
            self.scopes.push(ScopeFrame {
                qname: qname.clone(),
                namespace_uri: namespace_uri.clone(),
                bindings,
            });
            Ok(XmlEvent::Start {
                qname,
                namespace_uri,
                attrs,
                raw,
            })
        }
    }

    pub fn has_seen_root(&self) -> bool {
        self.seen_root
    }
}

fn parse_tag_head(
    inner: &str,
    max_attrs: usize,
) -> Result<(String, Vec<XmlAttr>, Vec<(String, String)>), PackageError> {
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if name_start == i {
        return Err(PackageError::Xml("Empty XML element name".to_string()));
    }
    let qname = inner[name_start..i].to_string();
    let mut attrs = Vec::new();
    let mut bindings = Vec::new();
    let mut seen_names: HashSet<&str> = HashSet::new();

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let attr_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let attr_name = &inner[attr_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            return Err(PackageError::Xml(format!(
                "Malformed XML attribute '{attr_name}' on '<{qname}>'"
            )));
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(PackageError::Xml(format!(
                "Missing attribute value for '{attr_name}' on '<{qname}>'"
            )));
        }
        let q = bytes[i];
        if q != b'"' && q != b'\'' {
            return Err(PackageError::Xml(format!(
                "Unquoted XML attribute value for '{attr_name}' on '<{qname}>'"
            )));
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != q {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(PackageError::Xml(format!(
                "Unterminated quote for attribute '{attr_name}' on '<{qname}>'"
            )));
        }
        let raw_val = &inner[val_start..i];
        i += 1;

        if !seen_names.insert(attr_name) {
            return Err(PackageError::Xml(format!(
                "Duplicate XML attribute '{attr_name}' on '<{qname}>'"
            )));
        }
        if attrs.len() >= max_attrs {
            return Err(PackageError::SecurityLimit(format!(
                "XML attribute count exceeds limit ({max_attrs}) on '<{qname}>'"
            )));
        }
        let value = unescape_xml_entities(raw_val)?;
        if attr_name == "xmlns" {
            bindings.push((String::new(), value.clone()));
        } else if let Some(pfx) = attr_name.strip_prefix("xmlns:") {
            bindings.push((pfx.to_string(), value.clone()));
        }
        attrs.push(XmlAttr {
            name: attr_name.to_string(),
            value,
        });
    }

    Ok((qname, attrs, bindings))
}

/// Validates that an XML stream is well-formed (matching tags, valid UTF-8, valid namespaces, bounded).
pub fn validate_xml_well_formed<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<(), PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    loop {
        match xml.next_event()? {
            XmlEvent::Eof => break,
            _ => {}
        }
    }
    if !xml.has_seen_root() {
        return Err(PackageError::Xml("XML document has no root element".to_string()));
    }
    Ok(())
}
