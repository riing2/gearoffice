//! Acceptance test suite for PDF Opening, XRef Recovery, Header Preamble Tolerance,
//! Password-Protected Decryption, Multi-Page Rendering, Unicode Paths, and Native Editing.

use std::sync::Arc;

use ibis_office_pdf::PdfViewerState;
use ibis_office_pdf::engine::PdfEditSession;
use ibis_office_pdf::stream_edit::{
    PdfSavePolicy, apply_session_to_pdf_bytes_with_policy, extract_page_stream_info_from_bytes,
};
use ibis_pdf::PdfContainer;
use ibis_pdf::crypt::PASSWORD_REQUIRED_ERR;

/// Construct a valid multi-page PDF with given page texts (using Type1 Helvetica).
fn build_multipage_pdf(pages: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets: Vec<usize> = vec![0]; // obj 0

    let page_count = pages.len();
    // Obj 1: Catalog, Obj 2: Pages, Obj 3: Font
    // For page i (0..page_count):
    //   Page obj = 4 + 2*i
    //   Content obj = 5 + 2*i
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    offsets.push(out.len());
    let kids: String = (0..page_count)
        .map(|i| format!("{} 0 R", 4 + 2 * i))
        .collect::<Vec<_>>()
        .join(" ");
    out.extend_from_slice(
        format!("2 0 obj\n<< /Type /Pages /Kids [ {kids} ] /Count {page_count} >>\nendobj\n")
            .as_bytes(),
    );

    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n",
    );

    for (i, text) in pages.iter().enumerate() {
        let page_obj = 4 + 2 * i;
        let content_obj = 5 + 2 * i;
        let escaped = text.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
        let stream = format!("BT\n/F1 14 Tf\n72 720 Td\n({escaped}) Tj\nET\n");

        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{page_obj} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_obj} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );

        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{content_obj} 0 obj\n<< /Length {} >>\nstream\n{stream}endstream\nendobj\n",
                stream.len()
            )
            .as_bytes(),
        );
    }

    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for &off in &offsets[1..] {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    out
}

/// Minimal RFC 1321 MD5 implementation for building synthetic ISO 32000-1 RC4-128 encrypted PDFs in tests.
fn md5_digest(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in chunk.chunks_exact(4).enumerate() {
            m[i] = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            b = b.wrapping_add(a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]).rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// Build a valid RC4-128 (V=2, R=3) password-encrypted single-page PDF using ISO 32000-1 Algorithms 2, 3, 5.
fn build_encrypted_pdf_rc4_128(user_password: &str, text: &str) -> Vec<u8> {
    const PAD: [u8; 32] = [
        0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
        0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
    ];
    fn pad32(pw: &[u8]) -> [u8; 32] {
        let mut out = PAD;
        let n = pw.len().min(32);
        out[..n].copy_from_slice(&pw[..n]);
        if n < 32 {
            out[n..].copy_from_slice(&PAD[..32 - n]);
        }
        out
    }
    fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize);
        }
        let (mut i, mut j) = (0u8, 0u8);
        data.iter()
            .map(|&b| {
                i = i.wrapping_add(1);
                j = j.wrapping_add(s[i as usize]);
                s.swap(i as usize, j as usize);
                b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
            })
            .collect()
    }
    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02X}")).collect()
    }

    let id0 = b"0123456789ABCDEF";
    let p: i32 = -4; // all permissions allowed
    let o_bytes = [0x42u8; 32]; // owner entry (sufficient for user-password validation)

    // Algorithm 2 (R=3, 128-bit = 16 bytes)
    let mut k_in = Vec::new();
    k_in.extend_from_slice(&pad32(user_password.as_bytes()));
    k_in.extend_from_slice(&o_bytes);
    k_in.extend_from_slice(&p.to_le_bytes());
    k_in.extend_from_slice(id0);
    let mut key = md5_digest(&k_in).to_vec();
    for _ in 0..50 {
        key = md5_digest(&key[..16]).to_vec();
    }
    key.truncate(16);

    // Algorithm 5: /U
    let mut u_in = Vec::new();
    u_in.extend_from_slice(&PAD);
    u_in.extend_from_slice(id0);
    let mut u_val = rc4(&key, &md5_digest(&u_in));
    for i in 1..=19u8 {
        let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
        u_val = rc4(&k, &u_val);
    }
    u_val.extend_from_slice(&[0u8; 16]); // 32 bytes total

    // Encrypt content stream for object 5 gen 0
    let plain_stream = format!("BT\n/F1 14 Tf\n72 720 Td\n({text}) Tj\nET\n");
    let mut obj_in = Vec::new();
    obj_in.extend_from_slice(&key);
    obj_in.extend_from_slice(&5u32.to_le_bytes()[..3]);
    obj_in.extend_from_slice(&0u16.to_le_bytes());
    let obj_key = md5_digest(&obj_in);
    let enc_stream = rc4(&obj_key[..16], plain_stream.as_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets: Vec<usize> = vec![0];

    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [ 4 0 R ] /Count 1 >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(b"4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(format!("5 0 obj\n<< /Length {} >>\nstream\n", enc_stream.len()).as_bytes());
    out.extend_from_slice(&enc_stream);
    out.extend_from_slice(b"\nendstream\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(
        format!(
            "6 0 obj\n<< /Filter /Standard /V 2 /R 3 /Length 128 /P {p} /O <{}> /U <{}> >>\nendobj\n",
            to_hex(&o_bytes),
            to_hex(&u_val),
        )
        .as_bytes(),
    );

    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for &off in &offsets[1..] {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Encrypt 6 0 R /ID [<{}> <{}>] >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len(),
            to_hex(id0),
            to_hex(id0),
        )
        .as_bytes(),
    );
    out
}

#[test]
fn pdf_opens_single_and_multipage_25_pages_and_interprets_scenes() {
    let single = build_multipage_pdf(&["GearOffice Single Page PDF"]);
    let mut viewer = PdfViewerState::open(Arc::<[u8]>::from(single)).expect("open single-page PDF");
    assert_eq!(viewer.pages.len(), 1);
    let scene = viewer.page_scene(0).expect("interpret page 0");
    assert!(
        scene.text_index.plain_text().contains("GearOffice Single Page PDF"),
        "expected extracted text span, got: {:?}",
        scene.text_index.plain_text()
    );

    let owned: Vec<String> = (1..=25).map(|i| format!("Page {i} of 25")).collect();
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let multi = build_multipage_pdf(&refs);
    let mut multi_viewer = PdfViewerState::open(Arc::<[u8]>::from(multi)).expect("open 25-page PDF");
    assert_eq!(multi_viewer.pages.len(), 25);
    let p25 = multi_viewer.page_scene(24).expect("interpret page 25");
    assert!(p25.text_index.plain_text().contains("Page 25 of 25"));
}

#[test]
fn pdf_with_leading_bom_preamble_and_large_trailing_padding_opens_cleanly() {
    let base = build_multipage_pdf(&["Preamble & Padding Tolerance"]);
    let mut wrapped = Vec::new();
    // UTF-8 BOM + whitespace + comment bytes before `%PDF-` (ISO 32000-1 §7.5.2 allows within first 1024 bytes)
    wrapped.extend_from_slice(b"\xEF\xBB\xBF   \r\n% Leading garbage comment\r\n");
    wrapped.extend_from_slice(&base);
    // Append > 8 KB of trailing padding / comments after `%%EOF`
    wrapped.extend_from_slice(&vec![b' '; 8192]);
    wrapped.extend_from_slice(b"\n% trailing metadata\n");

    assert!(PdfContainer::find_pdf_header(&wrapped).is_some());
    let mut viewer = PdfViewerState::open(Arc::<[u8]>::from(wrapped)).expect("open wrapped PDF");
    assert_eq!(viewer.pages.len(), 1);
    let scene = viewer.page_scene(0).expect("interpret wrapped PDF page");
    assert!(scene.text_index.plain_text().contains("Preamble & Padding Tolerance"));
}

#[test]
fn pdf_with_damaged_xref_and_missing_startxref_recovers_automatically() {
    let base = build_multipage_pdf(&["Recovered From Corrupt XRef"]);
    // Strip the entire xref + trailer + startxref section to simulate a truncated/damaged PDF!
    let xref_idx = base
        .windows(b"xref\n".len())
        .position(|w| w == b"xref\n")
        .expect("xref present");
    let damaged = base[..xref_idx].to_vec();

    let mut viewer = PdfViewerState::open(Arc::<[u8]>::from(damaged))
        .expect("recovery scanner must open damaged PDF");
    assert_eq!(viewer.pages.len(), 1);
    let scene = viewer.page_scene(0).expect("interpret recovered PDF");
    assert!(
        scene.text_index.plain_text().contains("Recovered From Corrupt XRef"),
        "recovered page text must be readable, got: {:?}",
        scene.text_index.plain_text()
    );
}

#[test]
fn pdf_password_protected_prompts_rejects_wrong_and_opens_with_correct_password() {
    let enc = build_encrypted_pdf_rc4_128("gear2026", "Secret PDF Payload");

    // Without password -> PASSWORD_REQUIRED_ERR
    let err_no_pw = PdfContainer::from_bytes(Arc::<[u8]>::from(enc.clone()))
        .err()
        .expect("encrypted PDF without password must fail");
    assert_eq!(err_no_pw.to_string(), PASSWORD_REQUIRED_ERR);

    // Wrong password -> PASSWORD_REQUIRED_ERR
    let err_wrong_pw = PdfContainer::from_bytes_with_password(Arc::<[u8]>::from(enc.clone()), Some("wrong"))
        .err()
        .expect("wrong password must fail");
    assert_eq!(err_wrong_pw.to_string(), PASSWORD_REQUIRED_ERR);

    // Correct password -> opens and decrypts content stream!
    let mut viewer = PdfViewerState::open_with_password(Arc::<[u8]>::from(enc), Some("gear2026"))
        .expect("correct password must open encrypted PDF");
    assert_eq!(viewer.pages.len(), 1);
    let scene = viewer.page_scene(0).expect("interpret decrypted page");
    assert!(
        scene.text_index.plain_text().contains("Secret PDF Payload"),
        "decrypted page text must match original, got: {:?}",
        scene.text_index.plain_text()
    );
}

#[test]
fn pdf_unicode_path_native_edit_save_reopen_zero_ghosting() {
    let dir = std::env::temp_dir().join("gearoffice_pdf_accept_vi");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("Tài liệu tiếng Việt – Hợp đồng 2026.pdf");

    let original = build_multipage_pdf(&["Original Contract Line"]);
    std::fs::write(&path, &original).expect("write PDF to Unicode path");

    let disk_bytes = std::fs::read(&path).expect("read PDF from Unicode path");
    let mut viewer = PdfViewerState::open(Arc::<[u8]>::from(disk_bytes.clone())).expect("open Unicode-path PDF");
    let scene = viewer.page_scene(0).expect("scene");
    let stream_info = extract_page_stream_info_from_bytes(&disk_bytes, 0).expect("stream info");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &stream_info);
    let block_id = session.pages[&0].text_blocks[0].id;
    session.pages.get_mut(&0).unwrap().text_blocks[block_id].edited_text =
        "Updated Contract 2026".to_string();

    let applied = apply_session_to_pdf_bytes_with_policy(&disk_bytes, &session, PdfSavePolicy::Strict)
        .expect("native content-stream rewrite must succeed");
    std::fs::write(&path, &applied.bytes).expect("save edited PDF back to Unicode path");

    // Reopen saved file and verify ZERO old text ghosting & exact new text!
    let reopened_bytes = std::fs::read(&path).expect("re-read saved PDF");
    let mut reopened = PdfViewerState::open(Arc::<[u8]>::from(reopened_bytes)).expect("reopen edited PDF");
    let reopened_scene = reopened.page_scene(0).expect("interpret reopened PDF");
    let full_text = reopened_scene.text_index.plain_text();
    assert!(
        full_text.contains("Updated Contract 2026"),
        "reopened PDF must contain updated text, got: {full_text:?}"
    );
    assert!(
        !full_text.contains("Original Contract Line"),
        "old text must be cleanly removed with ZERO ghosting, got: {full_text:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
