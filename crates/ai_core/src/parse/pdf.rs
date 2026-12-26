//! PDF 文本层解析；无有效文本时提示需要 OCR。

use super::{ParseError, ParsedDoc};

/// 与 `[rag] pdf_max_pages` 默认值一致。
pub const MAX_PDF_PAGES: usize = 2000;

/// 解析 PDF 字节；提取文本层，有效字符不足 8 个视为扫描件。
pub fn parse_pdf(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    parse_pdf_with_max_pages(bytes, MAX_PDF_PAGES)
}

/// 同 [`parse_pdf`]，页数上限由调用方配置（`[rag] pdf_max_pages`）。
pub fn parse_pdf_with_max_pages(bytes: &[u8], max_pages: usize) -> Result<ParsedDoc, ParseError> {
    let doc = pdf_extract::Document::load_mem(bytes).map_err(classify_err)?;
    if doc.is_encrypted() {
        return Err(ParseError::Unsupported("PDF 已加密".to_string()));
    }
    if doc.get_pages().len() > max_pages {
        return Err(ParseError::TooLarge("PDF 页数超过上限".to_string()));
    }
    let text = pdf_extract::extract_text_from_mem(bytes).map_err(classify_err)?;
    let markdown = normalize_whitespace(&text);
    if markdown.chars().filter(|c| !c.is_whitespace()).count() < 8 {
        return Err(ParseError::NeedsOcr);
    }
    Ok(ParsedDoc {
        markdown,
        ..ParsedDoc::default()
    })
}

fn classify_err(e: impl std::fmt::Display) -> ParseError {
    let msg = e.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("password") || lower.contains("encrypt") {
        ParseError::Unsupported("PDF 已加密".to_string())
    } else {
        ParseError::Corrupt(msg)
    }
}

/// 行内折叠空白，保留段落换行，去掉首尾空行。
fn normalize_whitespace(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut pending_blank = false;
    for line in text.lines() {
        let normalized = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            pending_blank = !lines.is_empty();
            continue;
        }
        if pending_blank {
            lines.push(String::new());
            pending_blank = false;
        }
        lines.push(normalized);
    }
    lines.join("\n")
}
