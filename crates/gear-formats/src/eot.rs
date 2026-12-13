// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Clean-Room Embedded OpenType (`EOT`) Unpacker (`gear-formats` 2.0, §10).
//!
//! Implements the public W3C Embedded OpenType (EOT) File Format specification:
//! - Validates `MagicNumber == 0x504C` (`"LP"` at offset 34) and version (`0x00010000`, `0x00020001`, `0x00020002`).
//! - Parses variable-length UTF-16LE name records (`FamilyName`, `StyleName`, `VersionName`, `FullName`, optional `RootString`).
//! - Handles `TTEMBED_XORENCRYPTDATA` (`0x10000000`) XOR (`0x50`) decryption into raw TTF/OTF bytes.
//! - Explicitly flags `TTEMBED_TTCOMPRESSED` (`0x0001`, MicroType Express) rather than emitting corrupt font bytes.

const EOT_MAGIC_LP: u16 = 0x504C;
const TTEMBED_TTCOMPRESSED: u32 = 0x0000_0001;
const TTEMBED_XORENCRYPTDATA: u32 = 0x1000_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedEotFont {
    pub version: u32,
    pub family_name: String,
    pub style_name: String,
    pub full_name: String,
    pub was_xor_encrypted: bool,
    /// Raw TrueType/OpenType (`sfnt`) bytes ready for `ttf-parser` / `gear-typography`.
    pub sfnt_bytes: Vec<u8>,
}

/// Unpacks an Embedded OpenType (`.eot` / OOXML embedded font) container into raw `sfnt` font bytes.
pub fn unpack_eot_font(bytes: &[u8]) -> Result<UnpackedEotFont, String> {
    if bytes.len() < 82 {
        return Err("EOT header shorter than 82 bytes".to_string());
    }
    let eot_size = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let font_data_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let flags = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let magic = u16::from_le_bytes([bytes[34], bytes[35]]);

    if magic != EOT_MAGIC_LP {
        return Err(format!("invalid EOT magic 0x{magic:04X} (expected 0x504C)"));
    }
    if !matches!(version, 0x0001_0000 | 0x0002_0001 | 0x0002_0002) {
        return Err(format!("unsupported EOT version 0x{version:08X}"));
    }
    if eot_size > bytes.len() || font_data_size > bytes.len() {
        return Err("EOT header sizes exceed input buffer".to_string());
    }
    if (flags & TTEMBED_TTCOMPRESSED) != 0 {
        return Err(
            "EOT uses MicroType Express (MTX) compression; route to fallback unpacker".to_string(),
        );
    }

    // Walk variable-length UTF-16LE fields starting at offset 82 (`Padding1` + `FamilyNameSize`...)
    let mut pos = 82usize;
    let family_name = read_eot_utf16le_field(bytes, &mut pos)?;
    let style_name = read_eot_utf16le_field(bytes, &mut pos)?;
    let _version_name = read_eot_utf16le_field(bytes, &mut pos)?;
    let full_name = read_eot_utf16le_field(bytes, &mut pos)?;

    if version == 0x0002_0001 || version == 0x0002_0002 {
        let _root_string = read_eot_utf16le_field(bytes, &mut pos)?;
    }
    if version == 0x0002_0002 {
        // RootStringCheckSum (4) + EUDCCodePage (4) + Padding (2) + SignatureSize (2) + Signature + EUDCFlags (4) + EUDCFontSize (4)
        if pos + 12 > bytes.len() {
            return Err("truncated EOT v2.2 extended header".to_string());
        }
        pos += 8;
        let _sig = read_eot_utf16le_field(bytes, &mut pos)?;
        if pos + 8 > bytes.len() {
            return Err("truncated EOT v2.2 EUDC trailer".to_string());
        }
        let eudc_size =
            u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]])
                as usize;
        pos = pos.saturating_add(8).saturating_add(eudc_size);
    }

    if pos + font_data_size > bytes.len() {
        return Err("EOT FontData slice exceeds buffer".to_string());
    }
    let mut sfnt = bytes[pos..pos + font_data_size].to_vec();
    let was_xor = (flags & TTEMBED_XORENCRYPTDATA) != 0;
    if was_xor {
        for b in &mut sfnt {
            *b ^= 0x50;
        }
    }

    Ok(UnpackedEotFont {
        version,
        family_name,
        style_name,
        full_name,
        was_xor_encrypted: was_xor,
        sfnt_bytes: sfnt,
    })
}

fn read_eot_utf16le_field(bytes: &[u8], pos: &mut usize) -> Result<String, String> {
    if *pos + 4 > bytes.len() {
        return Err("truncated EOT name field header".to_string());
    }
    // 2-byte Padding + 2-byte byte-length
    let len_bytes = u16::from_le_bytes([bytes[*pos + 2], bytes[*pos + 3]]) as usize;
    *pos += 4;
    if *pos + len_bytes > bytes.len() {
        return Err("truncated EOT UTF-16LE field payload".to_string());
    }
    let slice = &bytes[*pos..*pos + len_bytes];
    *pos += len_bytes;
    let units: Vec<u16> = slice
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Ok(String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string())
}
