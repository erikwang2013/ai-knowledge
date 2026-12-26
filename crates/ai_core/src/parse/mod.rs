//! 文档解析统一入口：按来源类型分派到各格式解析器。

pub mod html;
pub mod office;
mod ooxml;
pub mod pdf;
pub mod text;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 原始文档来源类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    Markdown,
    Text,
    Html,
    Csv,
}

/// 解析结果：统一为 Markdown 正文，附标题与告警。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedDoc {
    pub markdown: String,
    pub title: Option<String>,
    pub warnings: Vec<String>,
}

/// 解析错误。
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("文档需要 OCR")]
    NeedsOcr,
    #[error("暂不支持的格式: {0}")]
    Unsupported(String),
    #[error("文件损坏: {0}")]
    Corrupt(String),
    #[error("文档过大: {0}")]
    TooLarge(String),
}

/// 按扩展名优先、MIME 其次推断来源类型；未知返回 `None`。
pub fn kind_from_filename(name: &str, mime: &str) -> Option<SourceKind> {
    if let Some(ext) = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) {
        let kind = match ext.as_str() {
            "pdf" => Some(SourceKind::Pdf),
            "docx" => Some(SourceKind::Docx),
            "xlsx" => Some(SourceKind::Xlsx),
            "pptx" => Some(SourceKind::Pptx),
            "md" | "markdown" => Some(SourceKind::Markdown),
            "txt" => Some(SourceKind::Text),
            "html" | "htm" => Some(SourceKind::Html),
            "csv" => Some(SourceKind::Csv),
            _ => None,
        };
        if kind.is_some() {
            return kind;
        }
    }
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "application/pdf" => Some(SourceKind::Pdf),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            Some(SourceKind::Docx)
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            Some(SourceKind::Xlsx)
        }
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            Some(SourceKind::Pptx)
        }
        "text/markdown" => Some(SourceKind::Markdown),
        "text/plain" => Some(SourceKind::Text),
        "text/html" | "application/xhtml+xml" => Some(SourceKind::Html),
        "text/csv" => Some(SourceKind::Csv),
        _ => None,
    }
}

/// 解析字节为 Markdown 文档（PDF 页数上限取默认 2000）。
pub fn parse_bytes(kind: SourceKind, bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    parse_bytes_with_limits(kind, bytes, pdf::MAX_PDF_PAGES)
}

/// 同 [`parse_bytes`]，PDF 页数上限可配置（`[rag] pdf_max_pages`）。
pub fn parse_bytes_with_limits(
    kind: SourceKind,
    bytes: &[u8],
    pdf_max_pages: usize,
) -> Result<ParsedDoc, ParseError> {
    match kind {
        SourceKind::Markdown | SourceKind::Text => text::parse_text(bytes),
        SourceKind::Html => html::parse_html(bytes),
        SourceKind::Csv => text::parse_csv(bytes),
        SourceKind::Docx => office::parse_docx(bytes),
        SourceKind::Pptx => office::parse_pptx(bytes),
        SourceKind::Xlsx => office::parse_xlsx(bytes),
        SourceKind::Pdf => pdf::parse_pdf_with_max_pages(bytes, pdf_max_pages),
    }
}
