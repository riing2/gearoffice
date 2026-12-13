// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! ISO 32000-1 PDF COS Object Model & Capability Gate (`gear-pdf` 1.0, §2, §3).
//!
//! Independent authoritative PDF model — NEVER forces PDF into a Word flow document!

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjRef {
    pub obj_num: u32,
    pub gen_num: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CosObject {
    Null,
    Bool(bool),
    Integer(i64),
    Real(f64),
    Name(String),
    LiteralString(Vec<u8>),
    HexString(Vec<u8>),
    Array(Vec<CosObject>),
    Dict(Vec<(String, CosObject)>),
    Stream {
        dict: Vec<(String, CosObject)>,
        raw_data: Vec<u8>,
    },
    Reference(ObjRef),
}

impl CosObject {
    pub fn as_dict(&self) -> Option<&[(String, CosObject)]> {
        match self {
            Self::Dict(d) | Self::Stream { dict: d, .. } => Some(d),
            _ => None,
        }
    }

    pub fn dict_get(&self, key: &str) -> Option<&CosObject> {
        self.as_dict()?
            .iter()
            .find_map(|(k, v)| (k == key).then_some(v))
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Integer(v) => Some(*v as f64),
            Self::Real(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_name(&self) -> Option<&str> {
        match self {
            Self::Name(n) => Some(n.as_str()),
            _ => None,
        }
    }

    pub fn as_ref(&self) -> Option<ObjRef> {
        match self {
            Self::Reference(r) => Some(*r),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[CosObject]> {
        match self {
            Self::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }
}

/// PDF rectangle in exact PDF user-space points (`1 pt = 1/72 inch`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfRect {
    pub llx: f64,
    pub lly: f64,
    pub urx: f64,
    pub ury: f64,
}

impl Default for PdfRect {
    fn default() -> Self {
        // Default A4 (`595.28 x 841.89` pt)
        Self {
            llx: 0.0,
            lly: 0.0,
            urx: 595.28,
            ury: 841.89,
        }
    }
}

impl PdfRect {
    pub fn width_pt(&self) -> f64 {
        (self.urx - self.llx).abs()
    }

    pub fn height_pt(&self) -> f64 {
        (self.ury - self.lly).abs()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfPageIndexEntry {
    pub page_index: usize,
    pub page_ref: ObjRef,
    pub media_box: PdfRect,
    pub crop_box: Option<PdfRect>,
    pub rotate_degrees: i32,
    pub content_refs: Vec<ObjRef>,
    pub has_annotations: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfAnnotation {
    pub subtype: String,
    pub rect: PdfRect,
    pub contents: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfFormField {
    pub name: String,
    pub field_type: String,
    pub value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfOutlineItem {
    pub title: String,
    pub target_page_index: Option<usize>,
}

/// Security & capability classification for an opened PDF (§3, §8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfCapabilityGate {
    pub native_read_supported: bool,
    pub native_render_supported: bool,
    pub native_edit_supported: bool,
    pub native_save_supported: bool,
    pub is_encrypted: bool,
    pub has_digital_signatures: bool,
    pub has_javascript_or_actions: bool,
    pub has_acroform: bool,
    pub unsupported_reasons: Vec<String>,
}
