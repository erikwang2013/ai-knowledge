use ai_core::parse::{ParseError, SourceKind, parse_bytes, parse_bytes_with_limits};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{}",
        env!("CARGO_MANIFEST_DIR"),
        name
    ))
    .unwrap()
}

#[test]
fn text_pdf_extracts_content() {
    let d = parse_bytes(SourceKind::Pdf, &fixture("sample.pdf")).unwrap();
    assert!(d.markdown.contains("PDF 示例内容"), "{}", d.markdown);
}

#[test]
fn scanned_pdf_without_text_layer_needs_ocr() {
    let r = parse_bytes(SourceKind::Pdf, &fixture("scanned.pdf"));
    assert!(
        matches!(r, Err(ParseError::NeedsOcr)),
        "无文本层应返回 NeedsOcr，实际 {r:?}"
    );
}

#[test]
fn garbage_pdf_is_corrupt() {
    let r = parse_bytes(SourceKind::Pdf, b"%PDF-1.4 broken");
    assert!(matches!(r, Err(ParseError::Corrupt(_))));
}

#[test]
fn pdf_over_page_limit_is_too_large() {
    let r = parse_bytes(SourceKind::Pdf, &pdf_with_pages(2001));
    assert!(
        matches!(r, Err(ParseError::TooLarge(ref msg)) if msg.contains("页数")),
        "超过 2000 页应返回 TooLarge，实际 {r:?}"
    );
}

#[test]
fn pdf_page_limit_is_configurable() {
    let bytes = pdf_with_pages(2);
    let r = parse_bytes_with_limits(SourceKind::Pdf, &bytes, 1);
    assert!(
        matches!(r, Err(ParseError::TooLarge(ref msg)) if msg.contains("页数")),
        "limit=1 应拒绝 2 页 PDF，实际 {r:?}"
    );
    // 上限放宽到 2 页后过页数检查；空白页无文本 → NeedsOcr
    let r = parse_bytes_with_limits(SourceKind::Pdf, &bytes, 2);
    assert!(
        matches!(r, Err(ParseError::NeedsOcr)),
        "limit=2 不应报 TooLarge，实际 {r:?}"
    );
}

/// 生成 `count` 个空白页的最小合法 PDF。
fn pdf_with_pages(count: usize) -> Vec<u8> {
    let mut bodies = Vec::with_capacity(count + 2);
    bodies.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids: Vec<String> = (0..count).map(|i| format!("{} 0 R", i + 3)).collect();
    bodies.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {count} >>",
        kids.join(" ")
    ));
    for _ in 0..count {
        bodies.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>".to_string());
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(bodies.len());
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    let size = bodies.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}
