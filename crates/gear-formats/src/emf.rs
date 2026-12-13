// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Clean-Room EMF (`[MS-EMF]`) & WMF (`[MS-WMF]`) Vector Record Decoder (`gear-formats` 2.0, §9).
//!
//! Decodes standard GDI vector records into a neutral `VectorMetafileScene` with strict record
//! count & byte bounds. Unsupported GDI+ / complex ROP records are counted in `skipped_records`
//! so callers can route high-complexity metafiles to fallback when needed.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetafileBounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VectorCommand {
    MoveTo { x: i32, y: i32 },
    LineTo { x: i32, y: i32 },
    Rectangle { left: i32, top: i32, right: i32, bottom: i32 },
    Ellipse { left: i32, top: i32, right: i32, bottom: i32 },
    Polygon { points: Vec<(i32, i32)>, closed: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorMetafileScene {
    pub is_wmf: bool,
    pub bounds: MetafileBounds,
    pub commands: Vec<VectorCommand>,
    pub skipped_records: usize,
}

const MAX_METAFILE_RECORDS: usize = 250_000;

/// Decodes an Enhanced Metafile (`[MS-EMF]`) binary payload into neutral vector commands.
pub fn decode_emf(bytes: &[u8]) -> Result<VectorMetafileScene, String> {
    if bytes.len() < 88 {
        return Err("EMF payload too short for EMR_HEADER".to_string());
    }
    let rec_type = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if rec_type != 1 || &bytes[40..44] != b" EMF" {
        return Err("invalid EMF header signature".to_string());
    }
    let bounds = MetafileBounds {
        left: read_i32(bytes, 8),
        top: read_i32(bytes, 12),
        right: read_i32(bytes, 16),
        bottom: read_i32(bytes, 20),
    };

    let mut commands = Vec::new();
    let mut skipped_records = 0usize;
    let mut pos = 0usize;
    let mut count = 0usize;

    while pos + 8 <= bytes.len() {
        count += 1;
        if count > MAX_METAFILE_RECORDS {
            return Err("EMF record limit exceeded".to_string());
        }
        let rtype = read_u32(bytes, pos);
        let rsize = read_u32(bytes, pos + 4) as usize;
        if rsize < 8 || pos + rsize > bytes.len() {
            return Err(format!("invalid EMF record size {rsize} at offset {pos}"));
        }
        let rec = &bytes[pos..pos + rsize];
        match rtype {
            1 => {} // EMR_HEADER
            14 => break, // EMR_EOF
            27 if rec.len() >= 16 => {
                // EMR_MOVETOEX
                commands.push(VectorCommand::MoveTo {
                    x: read_i32(rec, 8),
                    y: read_i32(rec, 12),
                });
            }
            54 if rec.len() >= 16 => {
                // EMR_LINETO
                commands.push(VectorCommand::LineTo {
                    x: read_i32(rec, 8),
                    y: read_i32(rec, 12),
                });
            }
            43 if rec.len() >= 24 => {
                // EMR_RECTANGLE
                commands.push(VectorCommand::Rectangle {
                    left: read_i32(rec, 8),
                    top: read_i32(rec, 12),
                    right: read_i32(rec, 16),
                    bottom: read_i32(rec, 20),
                });
            }
            42 if rec.len() >= 24 => {
                // EMR_ELLIPSE
                commands.push(VectorCommand::Ellipse {
                    left: read_i32(rec, 8),
                    top: read_i32(rec, 12),
                    right: read_i32(rec, 16),
                    bottom: read_i32(rec, 20),
                });
            }
            86 | 87 if rec.len() >= 28 => {
                // EMR_POLYGON16 / EMR_POLYLINE16
                let pt_count = read_u32(rec, 24) as usize;
                let max_pts = (rec.len() - 28) / 4;
                let n = pt_count.min(max_pts);
                let mut points = Vec::with_capacity(n);
                for i in 0..n {
                    let off = 28 + i * 4;
                    let x = i16::from_le_bytes([rec[off], rec[off + 1]]) as i32;
                    let y = i16::from_le_bytes([rec[off + 2], rec[off + 3]]) as i32;
                    points.push((x, y));
                }
                commands.push(VectorCommand::Polygon {
                    points,
                    closed: rtype == 86,
                });
            }
            _ => {
                skipped_records += 1;
            }
        }
        pos += rsize;
    }

    Ok(VectorMetafileScene {
        is_wmf: false,
        bounds,
        commands,
        skipped_records,
    })
}

/// Decodes a Placeable or Standard Windows Metafile (`[MS-WMF]`) into neutral vector commands.
pub fn decode_wmf(bytes: &[u8]) -> Result<VectorMetafileScene, String> {
    if bytes.len() < 18 {
        return Err("WMF payload too short".to_string());
    }
    let (mut pos, bounds) = if bytes.len() >= 40 && bytes[0..4] == [0xD7, 0xCD, 0xC6, 0x9A] {
        let b = MetafileBounds {
            left: i16::from_le_bytes([bytes[6], bytes[7]]) as i32,
            top: i16::from_le_bytes([bytes[8], bytes[9]]) as i32,
            right: i16::from_le_bytes([bytes[10], bytes[11]]) as i32,
            bottom: i16::from_le_bytes([bytes[12], bytes[13]]) as i32,
        };
        (22 + 18, b)
    } else {
        (
            18,
            MetafileBounds {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 1000,
            },
        )
    };

    let mut commands = Vec::new();
    let mut skipped_records = 0usize;
    let mut count = 0usize;

    while pos + 6 <= bytes.len() {
        count += 1;
        if count > MAX_METAFILE_RECORDS {
            return Err("WMF record limit exceeded".to_string());
        }
        let size_words = read_u32(bytes, pos) as usize;
        let size_bytes = size_words.saturating_mul(2);
        if size_bytes < 6 || pos + size_bytes > bytes.len() {
            return Err(format!("invalid WMF record size {size_bytes} at offset {pos}"));
        }
        let func = u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]);
        let rec = &bytes[pos..pos + size_bytes];
        match func {
            0x0000 => break, // META_EOF
            0x0214 if rec.len() >= 10 => {
                // META_MOVETO (y, x)
                let y = i16::from_le_bytes([rec[6], rec[7]]) as i32;
                let x = i16::from_le_bytes([rec[8], rec[9]]) as i32;
                commands.push(VectorCommand::MoveTo { x, y });
            }
            0x0213 if rec.len() >= 10 => {
                // META_LINETO (y, x)
                let y = i16::from_le_bytes([rec[6], rec[7]]) as i32;
                let x = i16::from_le_bytes([rec[8], rec[9]]) as i32;
                commands.push(VectorCommand::LineTo { x, y });
            }
            0x041B if rec.len() >= 14 => {
                // META_RECTANGLE (bottom, right, top, left)
                let bottom = i16::from_le_bytes([rec[6], rec[7]]) as i32;
                let right = i16::from_le_bytes([rec[8], rec[9]]) as i32;
                let top = i16::from_le_bytes([rec[10], rec[11]]) as i32;
                let left = i16::from_le_bytes([rec[12], rec[13]]) as i32;
                commands.push(VectorCommand::Rectangle {
                    left,
                    top,
                    right,
                    bottom,
                });
            }
            0x0418 if rec.len() >= 14 => {
                // META_ELLIPSE (bottom, right, top, left)
                let bottom = i16::from_le_bytes([rec[6], rec[7]]) as i32;
                let right = i16::from_le_bytes([rec[8], rec[9]]) as i32;
                let top = i16::from_le_bytes([rec[10], rec[11]]) as i32;
                let left = i16::from_le_bytes([rec[12], rec[13]]) as i32;
                commands.push(VectorCommand::Ellipse {
                    left,
                    top,
                    right,
                    bottom,
                });
            }
            _ => skipped_records += 1,
        }
        pos += size_bytes;
    }

    Ok(VectorMetafileScene {
        is_wmf: true,
        bounds,
        commands,
        skipped_records,
    })
}

#[inline]
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn read_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
