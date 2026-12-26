//! 纯文本 / Markdown 与 CSV 解析。

use super::{ParseError, ParsedDoc};

/// 按 UTF-8 严格解码，去 BOM 并统一换行为 `\n`。
pub fn parse_text(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    let raw = std::str::from_utf8(bytes)
        .map_err(|_| ParseError::Corrupt("不是有效的 UTF-8 文本".to_string()))?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let markdown = raw.replace("\r\n", "\n").replace('\r', "\n");
    Ok(ParsedDoc {
        markdown,
        ..ParsedDoc::default()
    })
}

/// 首行为表头，渲染为 Markdown 表格；空文件返回空 markdown。
pub fn parse_csv(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    if bytes.is_empty() {
        return Ok(ParsedDoc::default());
    }
    let mut rdr = csv::Reader::from_reader(bytes);
    let headers = rdr
        .headers()
        .map_err(|e| ParseError::Corrupt(format!("CSV 表头解析失败: {e}")))?
        .clone();
    if headers.is_empty() {
        return Ok(ParsedDoc::default());
    }
    let mut lines = Vec::new();
    lines.push(render_row(headers.iter()));
    lines.push(render_row(std::iter::repeat_n("---", headers.len())));
    for record in rdr.records() {
        let record = record.map_err(|e| ParseError::Corrupt(format!("CSV 解析失败: {e}")))?;
        lines.push(render_row(record.iter()));
    }
    let mut markdown = lines.join("\n");
    markdown.push('\n');
    Ok(ParsedDoc {
        markdown,
        ..ParsedDoc::default()
    })
}

fn render_row<'a>(cells: impl Iterator<Item = &'a str>) -> String {
    let escaped: Vec<String> = cells.map(escape_cell).collect();
    format!("| {} |", escaped.join(" | "))
}

fn escape_cell(cell: &str) -> String {
    cell.replace('|', "\\|")
        .replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
}
