use ai_core::parse::{ParseError, SourceKind, parse_bytes};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{}",
        env!("CARGO_MANIFEST_DIR"),
        name
    ))
    .unwrap()
}

#[test]
fn docx_extracts_heading_paragraph_and_table() {
    let d = parse_bytes(SourceKind::Docx, &fixture("sample.docx")).unwrap();
    assert!(d.markdown.contains("# 示例文档"), "{}", d.markdown);
    assert!(d.markdown.contains("这是 Word 段落"));
    assert!(d.markdown.contains("单元格A"));
}

#[test]
fn pptx_slides_in_numeric_order() {
    let d = parse_bytes(SourceKind::Pptx, &fixture("sample.pptx")).unwrap();
    let i1 = d.markdown.find("第一页要点").expect("应有第一页");
    let i2 = d.markdown.find("第二页要点").expect("应有第二页");
    assert!(i1 < i2, "幻灯片应按页码顺序: {}", d.markdown);
}

#[test]
fn xlsx_renders_sheet_as_markdown_table() {
    let d = parse_bytes(SourceKind::Xlsx, &fixture("sample.xlsx")).unwrap();
    assert!(d.markdown.contains("Sheet1"));
    assert!(d.markdown.contains("| 名称 | 数量 |"));
    assert!(d.markdown.contains("| 苹果 | 3 |"));
}

#[test]
fn corrupt_zip_is_corrupt_error() {
    let r = parse_bytes(SourceKind::Docx, b"not a zip");
    assert!(matches!(r, Err(ParseError::Corrupt(_))));
}

#[test]
fn zip_with_too_many_entries_is_corrupt() {
    // 构造 501 个条目的 zip（超过 500 上限）→ 必须拒收，不能无界解压
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for i in 0..501 {
            w.start_file(
                format!("f{i}.txt"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            std::io::Write::write_all(&mut w, b"x").unwrap();
        }
        w.finish().unwrap();
    }
    let r = parse_bytes(SourceKind::Docx, buf.get_ref());
    assert!(
        matches!(r, Err(ParseError::Corrupt(_))),
        "条目过多应判 Corrupt: {r:?}"
    );
}

#[test]
fn xxe_docx_is_rejected_or_stripped_without_leak() {
    let r = parse_bytes(SourceKind::Docx, &fixture("xxe.docx"));
    match r {
        Ok(d) => assert!(
            !d.markdown.contains("root:") && !d.markdown.contains("/bin/"),
            "不得读取本地文件: {}",
            d.markdown
        ),
        Err(ParseError::Corrupt(_)) => {}
        Err(e) => panic!("xxe 应被拒绝或安全剥离: {e:?}"),
    }
}

#[test]
fn billion_laughs_xlsx_fails_fast() {
    let start = std::time::Instant::now();
    let r = parse_bytes(SourceKind::Xlsx, &fixture("billion.xlsx"));
    assert!(
        matches!(r, Err(ParseError::Corrupt(_))),
        "实体膨胀应被拒绝: {r:?}"
    );
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "应快速失败"
    );
}

#[test]
fn deeply_nested_docx_xml_is_corrupt() {
    let mut inner = String::from("<w:t>深</w:t>");
    for _ in 0..300 {
        inner = format!("<w:p>{inner}</w:p>");
    }
    let xml = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{inner}</w:body></w:document>"#
    );
    let raw = zip_with(&[("word/document.xml", xml.as_bytes())]);
    let r = parse_bytes(SourceKind::Docx, &raw);
    assert!(
        matches!(r, Err(ParseError::Corrupt(_))),
        "嵌套过深应判 Corrupt: {r:?}"
    );
}

#[test]
fn pptx_sorts_slides_numerically_not_lexicographically() {
    let slide = |t: &str| {
        format!(
            r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
        )
    };
    let two = slide("第二页");
    let ten = slide("第十页");
    let raw = zip_with(&[
        ("ppt/slides/slide10.xml", ten.as_bytes()),
        ("ppt/slides/slide2.xml", two.as_bytes()),
    ]);
    let d = parse_bytes(SourceKind::Pptx, &raw).unwrap();
    let i2 = d.markdown.find("第二页").expect("应有第 2 页");
    let i10 = d.markdown.find("第十页").expect("应有第 10 页");
    assert!(i2 < i10, "幻灯片 2 应排在 10 前: {}", d.markdown);
    assert!(d.markdown.contains("## 幻灯片 2") && d.markdown.contains("## 幻灯片 10"));
}

#[test]
fn docx_skips_drawings_and_records_warning() {
    let xml = r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>正文</w:t></w:r></w:p><w:p><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>图内文字</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:p></w:body></w:document>"#;
    let raw = zip_with(&[("word/document.xml", xml.as_bytes())]);
    let d = parse_bytes(SourceKind::Docx, &raw).unwrap();
    assert!(d.markdown.contains("正文"));
    assert!(!d.markdown.contains("图内文字"), "{}", d.markdown);
    assert!(!d.warnings.is_empty());
}

fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut w, data).unwrap();
        }
        w.finish().unwrap();
    }
    buf.into_inner()
}
