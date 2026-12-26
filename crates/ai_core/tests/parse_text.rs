use ai_core::parse::{ParseError, SourceKind, kind_from_filename, parse_bytes};

#[test]
fn kind_detection_prefers_extension_then_mime() {
    assert_eq!(
        kind_from_filename("a.PDF", "application/octet-stream"),
        Some(SourceKind::Pdf)
    );
    assert_eq!(kind_from_filename("a.md", ""), Some(SourceKind::Markdown));
    assert_eq!(
        kind_from_filename("noext", "text/html; charset=utf-8"),
        Some(SourceKind::Html)
    );
    assert_eq!(
        kind_from_filename("a.bin", "application/octet-stream"),
        None
    );
}

#[test]
fn markdown_and_text_normalize_crlf_and_bom() {
    let raw = "\u{feff}# 标题\r\n\r\n正文\r\n";
    let d = parse_bytes(SourceKind::Markdown, raw.as_bytes()).unwrap();
    assert_eq!(d.markdown, "# 标题\n\n正文\n");
    let e = parse_bytes(SourceKind::Text, b"abc").unwrap();
    assert_eq!(e.markdown, "abc");
}

#[test]
fn html_extracts_title_and_drops_scripts_nav() {
    let html = "<html><head><title>示例页</title><script>alert(1)</script></head>\
        <body><nav>导航菜单</nav><article><h1>正文标题</h1><p>第一段内容。<a href=\"/x\">链接</a></p></article>\
        <footer>页脚</footer></body></html>";
    let d = parse_bytes(SourceKind::Html, html.as_bytes()).unwrap();
    assert_eq!(d.title.as_deref(), Some("示例页"));
    assert!(d.markdown.contains("正文标题") && d.markdown.contains("第一段内容"));
    assert!(
        !d.markdown.contains("alert(1)")
            && !d.markdown.contains("导航菜单")
            && !d.markdown.contains("页脚")
    );
}

#[test]
fn csv_renders_markdown_table_with_escaped_cells() {
    let csv = "名称,说明\nA,含|竖线\nB,\n";
    let d = parse_bytes(SourceKind::Csv, csv.as_bytes()).unwrap();
    assert!(d.markdown.contains("| 名称 | 说明 |"));
    assert!(d.markdown.contains("| --- | --- |"));
    assert!(d.markdown.contains("含\\|竖线"));
}

#[test]
fn invalid_utf8_text_is_corrupt() {
    let r = parse_bytes(SourceKind::Text, &[0xff, 0xfe, 0xfd]);
    assert!(matches!(r, Err(ParseError::Corrupt(_))));
}
