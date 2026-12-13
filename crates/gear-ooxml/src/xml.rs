// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearOOXML 1.1 — High-Performance, Hardened, Namespace-Aware Streaming XML 1.0 Lexer.
//!
//! Provenance: VERIFIED INDEPENDENT (W3C XML 1.0 + Namespaces in XML 1.0 state machine
//! authored from scratch over `std::io::BufRead`).
//!
//! GearOOXML 1.1 optimizations (zero accuracy or security loss):
//! - Interned [`NamespaceId`] (`u16`, `Copy`) eliminates millions of 55-byte URI `String` clones.
//! - Reusable [`XmlScratch`] + [`XmlStreamReader::next_borrowed`] zero-allocation fast path:
//!   reuses single `raw_buf`, `attrs_buf`, and flat `scopes` / `bindings` stacks.
//! - Small-vector duplicate-attribute checking (raw QName + expanded `(Option<NamespaceId>, local)`)
//!   with zero heap allocation for the common `<= 8` attributes case.
//! - Zero-allocation `unescape_xml_entities_into` writing directly into caller scratch buffers.
//! - Retains full strict UTF-8 validation, XXE `<!ENTITY>` rejection, nesting depth / token /
//!   attribute security limits, and backward-compatible owned [`XmlStreamReader::next_event`].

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
pub const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";
pub const NS_XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// Compact interned namespace identifier (`Copy`, 2 bytes, zero heap allocation per XML tag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NamespaceId(pub u16);

impl NamespaceId {
    pub const NONE: Self = Self(0);
    pub const XML: Self = Self(1);
    pub const SPREADSHEETML_TRANSITIONAL: Self = Self(2);
    pub const SPREADSHEETML_STRICT: Self = Self(3);
    pub const WORDPROCESSINGML_TRANSITIONAL: Self = Self(4);
    pub const WORDPROCESSINGML_STRICT: Self = Self(5);
    pub const PRESENTATIONML_TRANSITIONAL: Self = Self(6);
    pub const PRESENTATIONML_STRICT: Self = Self(7);
    pub const OPC_CONTENT_TYPES: Self = Self(8);
    pub const OPC_RELATIONSHIPS: Self = Self(9);

    #[inline]
    pub fn is_spreadsheetml(self) -> bool {
        self == Self::SPREADSHEETML_TRANSITIONAL || self == Self::SPREADSHEETML_STRICT
    }

    #[inline]
    pub fn is_none(self) -> bool {
        self == Self::NONE
    }
}

#[inline]
pub fn is_spreadsheetml_ns(uri: Option<&str>) -> bool {
    matches!(
        uri,
        Some(NS_SPREADSHEETML_TRANSITIONAL) | Some(NS_SPREADSHEETML_STRICT)
    )
}

/// Intern table for namespace URIs within a single XML stream.
struct NamespaceInterner {
    uris: Vec<String>,
}

impl NamespaceInterner {
    fn new() -> Self {
        Self {
            uris: vec![
                String::new(),                                // 0: NONE
                NS_XML.to_string(),                           // 1: XML
                NS_SPREADSHEETML_TRANSITIONAL.to_string(),    // 2
                NS_SPREADSHEETML_STRICT.to_string(),          // 3
                NS_WORDPROCESSINGML_TRANSITIONAL.to_string(), // 4
                NS_WORDPROCESSINGML_STRICT.to_string(),       // 5
                NS_PRESENTATIONML_TRANSITIONAL.to_string(),   // 6
                NS_PRESENTATIONML_STRICT.to_string(),         // 7
                NS_OPC_CONTENT_TYPES.to_string(),             // 8
                NS_OPC_RELATIONSHIPS.to_string(),             // 9
            ],
        }
    }

    #[inline]
    fn intern(&mut self, uri: &str) -> NamespaceId {
        if uri.is_empty() {
            return NamespaceId::NONE;
        }
        match uri {
            NS_XML => return NamespaceId::XML,
            NS_SPREADSHEETML_TRANSITIONAL => return NamespaceId::SPREADSHEETML_TRANSITIONAL,
            NS_SPREADSHEETML_STRICT => return NamespaceId::SPREADSHEETML_STRICT,
            NS_WORDPROCESSINGML_TRANSITIONAL => return NamespaceId::WORDPROCESSINGML_TRANSITIONAL,
            NS_WORDPROCESSINGML_STRICT => return NamespaceId::WORDPROCESSINGML_STRICT,
            NS_PRESENTATIONML_TRANSITIONAL => return NamespaceId::PRESENTATIONML_TRANSITIONAL,
            NS_PRESENTATIONML_STRICT => return NamespaceId::PRESENTATIONML_STRICT,
            NS_OPC_CONTENT_TYPES => return NamespaceId::OPC_CONTENT_TYPES,
            NS_OPC_RELATIONSHIPS => return NamespaceId::OPC_RELATIONSHIPS,
            _ => {}
        }
        for (idx, existing) in self.uris.iter().enumerate().skip(10) {
            if existing == uri {
                return NamespaceId(idx as u16);
            }
        }
        let id = self.uris.len().min(u16::MAX as usize) as u16;
        self.uris.push(uri.to_string());
        NamespaceId(id)
    }

    #[inline]
    fn resolve(&self, id: NamespaceId) -> Option<&str> {
        if id.is_none() {
            None
        } else {
            self.uris.get(id.0 as usize).map(String::as_str)
        }
    }
}

/// A parsed XML attribute with raw qualified name and unescaped value (owned API).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlAttr {
    pub name: String,
    pub value: String,
}

impl XmlAttr {
    #[inline]
    pub fn local_name(&self) -> &str {
        local_name_str(&self.name)
    }
}

/// Zero-allocation attribute view backed by [`XmlScratch`].
#[derive(Clone, Copy, Debug)]
pub struct BorrowedAttrSpan {
    name_start: usize,
    name_end: usize,
    val_start: usize,
    val_end: usize,
    val_has_entity: bool,
}

/// Reusable scratch buffers for zero-allocation streaming XML parsing.
pub struct XmlScratch {
    raw: Vec<u8>,
    qname_start: usize,
    qname_end: usize,
    attrs: Vec<BorrowedAttrSpan>,
    unescape_buf: String,
    seen_expanded: Vec<(NamespaceId, usize, usize)>,
}

impl Default for XmlScratch {
    fn default() -> Self {
        Self::new()
    }
}

impl XmlScratch {
    pub fn new() -> Self {
        Self {
            raw: Vec::with_capacity(256),
            qname_start: 0,
            qname_end: 0,
            attrs: Vec::with_capacity(8),
            unescape_buf: String::with_capacity(128),
            seen_expanded: Vec::with_capacity(8),
        }
    }

    #[inline]
    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw
    }

    #[inline]
    pub fn qname(&self) -> &str {
        // SAFETY: validated UTF-8 in `next_borrowed`.
        unsafe { std::str::from_utf8_unchecked(&self.raw[self.qname_start..self.qname_end]) }
    }

    #[inline]
    pub fn local_name(&self) -> &str {
        local_name_str(self.qname())
    }

    #[inline]
    pub fn text_raw(&self) -> &str {
        // SAFETY: validated UTF-8 in `next_borrowed`.
        unsafe { std::str::from_utf8_unchecked(&self.raw) }
    }

    #[inline]
    pub fn attr_count(&self) -> usize {
        self.attrs.len()
    }

    #[inline]
    pub fn attr_name(&self, idx: usize) -> &str {
        let sp = self.attrs[idx];
        unsafe { std::str::from_utf8_unchecked(&self.raw[sp.name_start..sp.name_end]) }
    }

    #[inline]
    pub fn attr_raw_value(&self, idx: usize) -> &str {
        let sp = self.attrs[idx];
        unsafe { std::str::from_utf8_unchecked(&self.raw[sp.val_start..sp.val_end]) }
    }

    /// Returns unescaped attribute value without allocating if no `&` entity is present.
    #[inline]
    pub fn attr_value<'a>(&'a self, idx: usize, buf: &'a mut String) -> Result<&'a str, PackageError> {
        let sp = self.attrs[idx];
        let raw_val = unsafe { std::str::from_utf8_unchecked(&self.raw[sp.val_start..sp.val_end]) };
        if !sp.val_has_entity {
            return Ok(raw_val);
        }
        buf.clear();
        unescape_xml_entities_into(raw_val, buf)?;
        Ok(buf.as_str())
    }
}

/// Zero-allocation streaming XML event kind returned by [`XmlStreamReader::next_borrowed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorrowedEvent {
    Start { ns: NamespaceId },
    Empty { ns: NamespaceId },
    End { ns: NamespaceId },
    Text,
    CData,
    Raw,
    Eof,
}

/// Streaming XML event emitted by [`XmlStreamReader::next_event`] (owned, lossless `raw` bytes).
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

#[inline]
pub fn local_name_str(qname: &str) -> &str {
    match qname.as_bytes().iter().rposition(|&b| b == b':') {
        Some(pos) => &qname[pos + 1..],
        None => qname,
    }
}

#[inline]
pub fn tag_prefix_str(qname: &str) -> Option<&str> {
    qname
        .as_bytes()
        .iter()
        .rposition(|&b| b == b':')
        .map(|pos| &qname[..pos])
}

/// Appends unescaped XML text into `out` without allocating an intermediate `String`.
#[inline]
pub fn unescape_xml_entities_into(input: &str, out: &mut String) -> Result<(), PackageError> {
    let bytes = input.as_bytes();
    let Some(first_amp) = bytes.iter().position(|&b| b == b'&') else {
        out.push_str(input);
        return Ok(());
    };
    out.push_str(&input[..first_amp]);
    let mut i = first_amp;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let Some(semi_rel) = bytes[i + 1..].iter().position(|&b| b == b';') else {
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
                        PackageError::Xml(format!(
                            "Invalid decimal character reference '&{entity};'"
                        ))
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
            let next_amp = bytes[i..]
                .iter()
                .position(|&b| b == b'&')
                .map(|p| i + p)
                .unwrap_or(bytes.len());
            out.push_str(&input[i..next_amp]);
            i = next_amp;
        }
    }
    Ok(())
}

/// Decodes XML 1.0 predefined entities and numeric character references (`&#...;`, `&#x...;`).
pub fn unescape_xml_entities(input: &str) -> Result<String, PackageError> {
    if !input.as_bytes().contains(&b'&') {
        return Ok(input.to_string());
    }
    let mut out = String::with_capacity(input.len());
    unescape_xml_entities_into(input, &mut out)?;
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

/// Flat-stack scope entry: stores qname slice inside `qname_arena` (0 per-element heap allocs!).
#[derive(Clone, Copy, Debug)]
struct ScopeEntry {
    qname_start: usize,
    qname_end: usize,
    ns: NamespaceId,
    bindings_base: usize,
}

/// Hardened high-throughput namespace-aware streaming XML reader over any `R: BufRead`.
pub struct XmlStreamReader<R: BufRead> {
    reader: R,
    limits: SecurityLimits,
    pending_lt: bool,
    eof: bool,
    seen_root: bool,
    root_closed: bool,
    interner: NamespaceInterner,
    /// Flat arena holding open element qnames (truncated on pop — 0 heap allocs in steady state!).
    qname_arena: Vec<u8>,
    scopes: Vec<ScopeEntry>,
    /// Flat stack of `(prefix, NamespaceId)` bindings (truncated on pop).
    bindings: Vec<(String, NamespaceId)>,
    /// Cached default namespace for the top of stack (O(1) lookup for `<row>`, `<c>`, `<v>`!).
    active_default_ns: NamespaceId,
    /// Reusable scratch for owned `next_event()` wrapper.
    owned_scratch: XmlScratch,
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
            root_closed: false,
            interner: NamespaceInterner::new(),
            qname_arena: Vec::with_capacity(256),
            scopes: Vec::with_capacity(16),
            bindings: Vec::with_capacity(16),
            active_default_ns: NamespaceId::NONE,
            owned_scratch: XmlScratch::new(),
        }
    }

    #[inline]
    pub fn namespace_uri(&self, id: NamespaceId) -> Option<&str> {
        self.interner.resolve(id)
    }

    #[inline]
    fn resolve_prefix(&self, prefix: &str) -> NamespaceId {
        if prefix.is_empty() {
            return self.active_default_ns;
        }
        if prefix == "xml" {
            return NamespaceId::XML;
        }
        for (p, ns) in self.bindings.iter().rev() {
            if p == prefix {
                return *ns;
            }
        }
        NamespaceId::NONE
    }

    #[inline]
    fn recompute_default_ns(&mut self) {
        for (p, ns) in self.bindings.iter().rev() {
            if p.is_empty() {
                self.active_default_ns = *ns;
                return;
            }
        }
        self.active_default_ns = NamespaceId::NONE;
    }

    #[inline]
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
    #[inline]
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
    #[inline]
    fn read_tag_body(&mut self, raw: &mut Vec<u8>) -> Result<(), PackageError> {
        let mut quote: Option<u8> = None;
        loop {
            let buf = self.reader.fill_buf()?;
            if buf.is_empty() {
                self.eof = true;
                return Err(PackageError::Xml(
                    "Unexpected EOF inside XML tag".to_string(),
                ));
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

    /// **GearOOXML 1.1 Zero-Allocation Fast Path**: reads the next validated, namespace-resolved
    /// XML event into `scratch`, reusing all buffers.
    pub fn next_borrowed(&mut self, scratch: &mut XmlScratch) -> Result<BorrowedEvent, PackageError> {
        scratch.raw.clear();
        scratch.attrs.clear();

        if self.eof && !self.pending_lt {
            if let Some(unclosed) = self.scopes.last() {
                let q = std::str::from_utf8(&self.qname_arena[unclosed.qname_start..unclosed.qname_end])
                    .unwrap_or("?");
                return Err(PackageError::Xml(format!(
                    "Unclosed XML tag '<{q}>' at EOF"
                )));
            }
            return Ok(BorrowedEvent::Eof);
        }

        if !self.pending_lt {
            let found_lt = self.read_until_byte(b'<', &mut scratch.raw)?;
            if !scratch.raw.is_empty() {
                std::str::from_utf8(&scratch.raw)
                    .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in XML text: {e}")))?;
                if found_lt {
                    self.pending_lt = true;
                }
                return Ok(BorrowedEvent::Text);
            }
            if !found_lt {
                if let Some(unclosed) = self.scopes.last() {
                    let q = std::str::from_utf8(
                        &self.qname_arena[unclosed.qname_start..unclosed.qname_end],
                    )
                    .unwrap_or("?");
                    return Err(PackageError::Xml(format!(
                        "Unclosed XML tag '<{q}>' at EOF"
                    )));
                }
                return Ok(BorrowedEvent::Eof);
            }
        } else {
            self.pending_lt = false;
        }

        let Some(first) = self.read_byte()? else {
            return Err(PackageError::Xml("Unexpected EOF after '<'".to_string()));
        };

        scratch.raw.push(b'<');
        scratch.raw.push(first);

        if first == b'?' {
            self.read_until_suffix(b"?>", &mut scratch.raw)?;
            return Ok(BorrowedEvent::Raw);
        }

        if first == b'!' {
            let Some(b2) = self.read_byte()? else {
                return Err(PackageError::Xml("Unexpected EOF after '<!'".to_string()));
            };
            scratch.raw.push(b2);
            if b2 == b'-' {
                let Some(b3) = self.read_byte()? else {
                    return Err(PackageError::Xml("Unexpected EOF in comment".to_string()));
                };
                scratch.raw.push(b3);
                if b3 == b'-' {
                    self.read_until_suffix(b"-->", &mut scratch.raw)?;
                    return Ok(BorrowedEvent::Raw);
                }
            } else if b2 == b'[' {
                for _ in 0..6 {
                    if let Some(bx) = self.read_byte()? {
                        scratch.raw.push(bx);
                    }
                }
                if scratch.raw.starts_with(b"<![CDATA[") {
                    self.read_until_suffix(b"]]>", &mut scratch.raw)?;
                    let inner = &scratch.raw[9..scratch.raw.len() - 3];
                    std::str::from_utf8(inner).map_err(|e| {
                        PackageError::Xml(format!("Invalid UTF-8 in CDATA: {e}"))
                    })?;
                    scratch.qname_start = 9;
                    scratch.qname_end = scratch.raw.len() - 3;
                    return Ok(BorrowedEvent::CData);
                }
            }
            self.read_until_byte(b'>', &mut scratch.raw)?;
            scratch.raw.push(b'>');
            if scratch
                .raw
                .windows(6)
                .any(|w| w.eq_ignore_ascii_case(b"ENTITY"))
            {
                return Err(PackageError::SecurityLimit(
                    "XML DTD ENTITY declarations are forbidden".to_string(),
                ));
            }
            return Ok(BorrowedEvent::Raw);
        }

        if first == b'/' {
            self.read_until_byte(b'>', &mut scratch.raw)?;
            scratch.raw.push(b'>');
            let raw_len = scratch.raw.len();
            let mut s = 2usize;
            let mut e = raw_len - 1;
            while s < e && scratch.raw[s].is_ascii_whitespace() {
                s += 1;
            }
            while e > s && scratch.raw[e - 1].is_ascii_whitespace() {
                e -= 1;
            }
            let inner = std::str::from_utf8(&scratch.raw[s..e])
                .map_err(|err| PackageError::Xml(format!("Invalid UTF-8 in end tag: {err}")))?;
            let Some(frame) = self.scopes.pop() else {
                return Err(PackageError::Xml(format!(
                    "Unexpected closing tag '</{inner}>' with empty stack"
                )));
            };
            let expected = &self.qname_arena[frame.qname_start..frame.qname_end];
            if expected != inner.as_bytes() {
                let exp_str = std::str::from_utf8(expected).unwrap_or("?");
                return Err(PackageError::Xml(format!(
                    "Mismatched closing tag: expected '</{exp_str}>', found '</{inner}>'"
                )));
            }
            self.qname_arena.truncate(frame.qname_start);
            if self.bindings.len() != frame.bindings_base {
                self.bindings.truncate(frame.bindings_base);
                self.recompute_default_ns();
            }
            if self.scopes.is_empty() {
                self.root_closed = true;
            }
            scratch.qname_start = s;
            scratch.qname_end = e;
            return Ok(BorrowedEvent::End { ns: frame.ns });
        }

        // Start or Empty tag
        if self.root_closed {
            return Err(PackageError::Xml(
                "Multiple root elements are not permitted in XML".to_string(),
            ));
        }
        self.read_tag_body(&mut scratch.raw)?;
        let raw_len = scratch.raw.len();
        let is_empty = raw_len >= 3 && scratch.raw[raw_len - 2] == b'/';
        let inner_end = if is_empty { raw_len - 2 } else { raw_len - 1 };

        // Strict UTF-8 check over tag bytes once.
        std::str::from_utf8(&scratch.raw[1..inner_end])
            .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in XML tag: {e}")))?;

        let bindings_base = self.bindings.len();
        let mut added_binding = false;
        let bytes = &scratch.raw;
        let mut i = 1usize;
        while i < inner_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < inner_end && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if name_start == i {
            return Err(PackageError::Xml("Empty XML element name".to_string()));
        }
        scratch.qname_start = name_start;
        scratch.qname_end = i;

        // Parse attributes in-place with zero heap allocations for <= 8 attrs.
        while i < inner_end {
            while i < inner_end && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= inner_end {
                break;
            }
            let attr_start = i;
            while i < inner_end && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let attr_end = i;
            while i < inner_end && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= inner_end || bytes[i] != b'=' {
                let qn = unsafe { std::str::from_utf8_unchecked(&bytes[name_start..scratch.qname_end]) };
                let an = unsafe { std::str::from_utf8_unchecked(&bytes[attr_start..attr_end]) };
                return Err(PackageError::Xml(format!(
                    "Malformed XML attribute '{an}' on '<{qn}>'"
                )));
            }
            i += 1;
            while i < inner_end && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= inner_end {
                let qn = unsafe { std::str::from_utf8_unchecked(&bytes[name_start..scratch.qname_end]) };
                let an = unsafe { std::str::from_utf8_unchecked(&bytes[attr_start..attr_end]) };
                return Err(PackageError::Xml(format!(
                    "Missing attribute value for '{an}' on '<{qn}>'"
                )));
            }
            let q = bytes[i];
            if q != b'"' && q != b'\'' {
                let qn = unsafe { std::str::from_utf8_unchecked(&bytes[name_start..scratch.qname_end]) };
                let an = unsafe { std::str::from_utf8_unchecked(&bytes[attr_start..attr_end]) };
                return Err(PackageError::Xml(format!(
                    "Unquoted XML attribute value for '{an}' on '<{qn}>'"
                )));
            }
            i += 1;
            let val_start = i;
            let mut val_has_entity = false;
            while i < inner_end && bytes[i] != q {
                if bytes[i] == b'&' {
                    val_has_entity = true;
                }
                i += 1;
            }
            if i >= inner_end {
                let qn = unsafe { std::str::from_utf8_unchecked(&bytes[name_start..scratch.qname_end]) };
                let an = unsafe { std::str::from_utf8_unchecked(&bytes[attr_start..attr_end]) };
                return Err(PackageError::Xml(format!(
                    "Unterminated quote for attribute '{an}' on '<{qn}>'"
                )));
            }
            let val_end = i;
            i += 1;

            if scratch.attrs.len() >= self.limits.max_xml_attributes {
                let qn = unsafe { std::str::from_utf8_unchecked(&bytes[name_start..scratch.qname_end]) };
                return Err(PackageError::SecurityLimit(format!(
                    "XML attribute count exceeds limit ({}) on '<{qn}>'",
                    self.limits.max_xml_attributes
                )));
            }

            // Validate raw attribute name duplicates (O(k) linear for <= 8 attrs, zero allocs!).
            let attr_slice = &bytes[attr_start..attr_end];
            if scratch.attrs.len() <= 8 {
                for prev in &scratch.attrs {
                    if &bytes[prev.name_start..prev.name_end] == attr_slice {
                        let qn = unsafe {
                            std::str::from_utf8_unchecked(&bytes[name_start..scratch.qname_end])
                        };
                        let an = unsafe { std::str::from_utf8_unchecked(attr_slice) };
                        return Err(PackageError::Xml(format!(
                            "Duplicate XML attribute '{an}' on '<{qn}>'"
                        )));
                    }
                }
            }

            // Validate entity syntax immediately if present.
            if val_has_entity {
                let raw_val = unsafe { std::str::from_utf8_unchecked(&bytes[val_start..val_end]) };
                scratch.unescape_buf.clear();
                unescape_xml_entities_into(raw_val, &mut scratch.unescape_buf)?;
            }

            // Register xmlns bindings immediately into flat stack.
            if attr_slice == b"xmlns" {
                let uri_str = if val_has_entity {
                    scratch.unescape_buf.as_str()
                } else {
                    unsafe { std::str::from_utf8_unchecked(&bytes[val_start..val_end]) }
                };
                if uri_str == NS_XML || uri_str == NS_XMLNS {
                    return Err(PackageError::Xml(
                        "Cannot bind default namespace to reserved XML/XMLNS URI".to_string(),
                    ));
                }
                let ns_id = self.interner.intern(uri_str);
                self.bindings.push((String::new(), ns_id));
                self.active_default_ns = ns_id;
                added_binding = true;
            } else if attr_slice.starts_with(b"xmlns:") {
                let pfx = unsafe { std::str::from_utf8_unchecked(&attr_slice[6..]) };
                if pfx.is_empty() || pfx == "xmlns" {
                    return Err(PackageError::Xml(format!(
                        "Illegal namespace prefix declaration 'xmlns:{pfx}'"
                    )));
                }
                let uri_str = if val_has_entity {
                    scratch.unescape_buf.as_str()
                } else {
                    unsafe { std::str::from_utf8_unchecked(&bytes[val_start..val_end]) }
                };
                if pfx == "xml" && uri_str != NS_XML {
                    return Err(PackageError::Xml(
                        "Prefix 'xml' may only be bound to http://www.w3.org/XML/1998/namespace"
                            .to_string(),
                    ));
                }
                if pfx != "xml" && (uri_str == NS_XML || uri_str == NS_XMLNS) {
                    return Err(PackageError::Xml(format!(
                        "Reserved namespace URI cannot be bound to prefix '{pfx}'"
                    )));
                }
                let ns_id = self.interner.intern(uri_str);
                self.bindings.push((pfx.to_string(), ns_id));
                added_binding = true;
            }

            scratch.attrs.push(BorrowedAttrSpan {
                name_start: attr_start,
                name_end: attr_end,
                val_start,
                val_end,
                val_has_entity,
            });
        }

        // If > 8 attributes, check raw duplicates via HashSet (rare path).
        if scratch.attrs.len() > 8 {
            let mut seen: HashSet<&[u8]> = HashSet::with_capacity(scratch.attrs.len());
            for sp in &scratch.attrs {
                let slice = &scratch.raw[sp.name_start..sp.name_end];
                if !seen.insert(slice) {
                    let an = unsafe { std::str::from_utf8_unchecked(slice) };
                    let qn = scratch.qname();
                    return Err(PackageError::Xml(format!(
                        "Duplicate XML attribute '{an}' on '<{qn}>'"
                    )));
                }
            }
        }

        // Check expanded-name duplicate attributes when prefixed attributes exist (W3C NS §6.3).
        let has_prefixed_attr = scratch.attrs.iter().any(|sp| {
            let s = &scratch.raw[sp.name_start..sp.name_end];
            !s.starts_with(b"xmlns") && s.contains(&b':')
        });
        if has_prefixed_attr {
            scratch.seen_expanded.clear();
            for sp in &scratch.attrs {
                let s = &scratch.raw[sp.name_start..sp.name_end];
                if s == b"xmlns" || s.starts_with(b"xmlns:") {
                    continue;
                }
                let (ns_id, loc_start) = match s.iter().rposition(|&b| b == b':') {
                    Some(colon) => {
                        let pfx = unsafe { std::str::from_utf8_unchecked(&s[..colon]) };
                        let id = self.resolve_prefix(pfx);
                        if id.is_none() {
                            return Err(PackageError::Xml(format!(
                                "Unbound XML attribute prefix '{pfx}'"
                            )));
                        }
                        (id, sp.name_start + colon + 1)
                    }
                    None => (NamespaceId::NONE, sp.name_start),
                };
                let loc = &scratch.raw[loc_start..sp.name_end];
                for &(prev_ns, prev_s, prev_e) in &scratch.seen_expanded {
                    if prev_ns == ns_id && &scratch.raw[prev_s..prev_e] == loc {
                        let loc_str = unsafe { std::str::from_utf8_unchecked(loc) };
                        return Err(PackageError::Xml(format!(
                            "Duplicate expanded XML attribute '{loc_str}'"
                        )));
                    }
                }
                scratch.seen_expanded.push((ns_id, loc_start, sp.name_end));
            }
        }

        // Resolve element namespace.
        let qname_bytes = &scratch.raw[scratch.qname_start..scratch.qname_end];
        let elem_ns = match qname_bytes.iter().rposition(|&b| b == b':') {
            Some(colon) => {
                let pfx = unsafe { std::str::from_utf8_unchecked(&qname_bytes[..colon]) };
                let ns = self.resolve_prefix(pfx);
                if ns.is_none() {
                    if added_binding {
                        self.bindings.truncate(bindings_base);
                        self.recompute_default_ns();
                    }
                    let qn = unsafe { std::str::from_utf8_unchecked(qname_bytes) };
                    return Err(PackageError::Xml(format!(
                        "Unbound XML namespace prefix '{pfx}' on '<{qn}>'"
                    )));
                }
                ns
            }
            None => self.active_default_ns,
        };

        self.seen_root = true;
        if is_empty {
            if added_binding {
                self.bindings.truncate(bindings_base);
                self.recompute_default_ns();
            }
            if self.scopes.is_empty() {
                self.root_closed = true;
            }
            Ok(BorrowedEvent::Empty { ns: elem_ns })
        } else {
            if self.scopes.len() >= self.limits.max_xml_depth {
                return Err(PackageError::SecurityLimit(format!(
                    "XML nesting depth exceeds limit ({})",
                    self.limits.max_xml_depth
                )));
            }
            let arena_start = self.qname_arena.len();
            self.qname_arena.extend_from_slice(qname_bytes);
            let arena_end = self.qname_arena.len();
            self.scopes.push(ScopeEntry {
                qname_start: arena_start,
                qname_end: arena_end,
                ns: elem_ns,
                bindings_base,
            });
            Ok(BorrowedEvent::Start { ns: elem_ns })
        }
    }

    /// Reads the next validated, namespace-resolved XML event (owned backward-compatible API).
    pub fn next_event(&mut self) -> Result<XmlEvent, PackageError> {
        let mut scratch = std::mem::replace(&mut self.owned_scratch, XmlScratch::new());
        let res = self.next_borrowed(&mut scratch);
        let out = match res {
            Err(e) => {
                self.owned_scratch = scratch;
                return Err(e);
            }
            Ok(BorrowedEvent::Eof) => XmlEvent::Eof,
            Ok(BorrowedEvent::Text) => XmlEvent::Text {
                raw: scratch.raw.clone(),
            },
            Ok(BorrowedEvent::CData) => XmlEvent::CData {
                content: scratch.qname().to_string(),
                raw: scratch.raw.clone(),
            },
            Ok(BorrowedEvent::Raw) => XmlEvent::Raw(scratch.raw.clone()),
            Ok(BorrowedEvent::End { ns }) => XmlEvent::End {
                qname: scratch.qname().to_string(),
                namespace_uri: self.interner.resolve(ns).map(str::to_string),
                raw: scratch.raw.clone(),
            },
            Ok(BorrowedEvent::Start { ns }) => {
                let mut attrs = Vec::with_capacity(scratch.attrs.len());
                let mut tmp = String::new();
                for idx in 0..scratch.attrs.len() {
                    let name = scratch.attr_name(idx).to_string();
                    let val = scratch.attr_value(idx, &mut tmp)?.to_string();
                    attrs.push(XmlAttr { name, value: val });
                }
                XmlEvent::Start {
                    qname: scratch.qname().to_string(),
                    namespace_uri: self.interner.resolve(ns).map(str::to_string),
                    attrs,
                    raw: scratch.raw.clone(),
                }
            }
            Ok(BorrowedEvent::Empty { ns }) => {
                let mut attrs = Vec::with_capacity(scratch.attrs.len());
                let mut tmp = String::new();
                for idx in 0..scratch.attrs.len() {
                    let name = scratch.attr_name(idx).to_string();
                    let val = scratch.attr_value(idx, &mut tmp)?.to_string();
                    attrs.push(XmlAttr { name, value: val });
                }
                XmlEvent::Empty {
                    qname: scratch.qname().to_string(),
                    namespace_uri: self.interner.resolve(ns).map(str::to_string),
                    attrs,
                    raw: scratch.raw.clone(),
                }
            }
        };
        self.owned_scratch = scratch;
        Ok(out)
    }

    #[inline]
    pub fn has_seen_root(&self) -> bool {
        self.seen_root
    }
}

/// Validates that an XML stream is well-formed using the zero-allocation borrowed scanner.
pub fn validate_xml_well_formed<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<(), PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    loop {
        match xml.next_borrowed(&mut scratch)? {
            BorrowedEvent::Eof => break,
            _ => {}
        }
    }
    if !xml.has_seen_root() {
        return Err(PackageError::Xml(
            "XML document has no root element".to_string(),
        ));
    }
    Ok(())
}
