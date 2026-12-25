//! Office (OOXML) 解析：DOCX / PPTX / XLSX 转为 Markdown。
//!
//! 所有 zip 与 XML 输入均按不可信数据处理：限制条目数、解压后总大小、
//! XML 嵌套深度与节点/属性总数，并拒绝 DTD 与实体声明。

use std::io::Cursor;

use calamine::{Data, Reader, Sheets, open_workbook_auto_from_rs};
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::ooxml::{
    attr_val, for_each_event, open_zip, read_index, read_part, resolve_ref, tag_name,
};
use super::{ParseError, ParsedDoc};

/// 解析 DOCX 字节，输出标题、段落与表格 Markdown。
pub fn parse_docx(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    let mut archive = open_zip(bytes)?;
    let mut total = 0u64;
    let xml = read_part(&mut archive, "word/document.xml", &mut total)?;
    let mut builder = DocxBuilder::default();
    for_each_event(&xml, |event| builder.on_event(event))?;
    Ok(ParsedDoc {
        markdown: builder.blocks.join("\n\n"),
        title: builder.title,
        warnings: builder.warnings,
    })
}

/// 解析 PPTX 字节，按 `slideN.xml` 的数字顺序输出每页文本。
pub fn parse_pptx(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    let mut archive = open_zip(bytes)?;
    let slides = slide_entries(&mut archive)?;
    let mut total = 0u64;
    let mut blocks = Vec::new();
    for (number, index) in slides {
        let data = read_index(&mut archive, index, &mut total)?;
        let xml = String::from_utf8(data)
            .map_err(|_| ParseError::Corrupt("幻灯片 XML 不是合法 UTF-8".into()))?;
        let mut paras: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut in_para = 0usize;
        let mut in_text = 0usize;
        for_each_event(&xml, |event| {
            match event {
                Event::Start(e) => match tag_name(&e) {
                    "p" => {
                        if in_para == 0 {
                            cur.clear();
                        }
                        in_para += 1;
                    }
                    "t" => in_text += 1,
                    _ => {}
                },
                Event::End(e) => match e.local_name().into_inner() {
                    "p" => {
                        in_para = in_para.saturating_sub(1);
                        if in_para == 0 {
                            let text = cur.trim().to_string();
                            if !text.is_empty() {
                                paras.push(text);
                            }
                            cur.clear();
                        }
                    }
                    "t" => in_text = in_text.saturating_sub(1),
                    _ => {}
                },
                Event::Text(e) => {
                    if in_para > 0 && in_text > 0 {
                        cur.push_str(&e.xml10_content());
                    }
                }
                Event::CData(e) => {
                    if in_para > 0 && in_text > 0 {
                        cur.push_str(&e.into_inner());
                    }
                }
                Event::GeneralRef(r) => {
                    if in_para > 0 && in_text > 0 {
                        if let Some(c) = resolve_ref(&r)? {
                            cur.push(c);
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        })?;
        blocks.push(format!("## 幻灯片 {number}"));
        blocks.extend(paras);
    }
    Ok(ParsedDoc {
        markdown: blocks.join("\n\n"),
        ..ParsedDoc::default()
    })
}

/// 解析 XLSX 字节，每个工作表输出为 Markdown 表格。
pub fn parse_xlsx(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    prevalidate_zip(bytes)?;
    let mut workbook: Sheets<Cursor<&[u8]>> = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| ParseError::Corrupt(format!("工作簿无效: {e}")))?;
    let names = workbook.sheet_names();
    let mut blocks = Vec::new();
    for name in names {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|e| ParseError::Corrupt(format!("工作表 {name} 读取失败: {e}")))?;
        blocks.push(format!("## {name}"));
        let rows: Vec<Vec<String>> = range
            .rows()
            .map(|row| row.iter().map(cell_text).collect())
            .collect();
        let table = render_table(&rows);
        if !table.is_empty() {
            blocks.push(table);
        }
    }
    Ok(ParsedDoc {
        markdown: blocks.join("\n\n"),
        ..ParsedDoc::default()
    })
}

/// 提前解压并校验所有条目，确保交给 calamine 的 XML 同样受控。
fn prevalidate_zip(bytes: &[u8]) -> Result<(), ParseError> {
    let mut archive = open_zip(bytes)?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let data = read_index(&mut archive, i, &mut total)?;
        let name = archive
            .name_for_index(i)
            .ok_or_else(|| ParseError::Corrupt("压缩包条目无效".into()))?
            .map_err(|e| ParseError::Corrupt(format!("压缩包条目名无效: {e}")))?;
        if is_xml_entry(&name, &data) {
            let xml = std::str::from_utf8(&data)
                .map_err(|_| ParseError::Corrupt(format!("{name} 不是合法 UTF-8")))?;
            for_each_event(xml, |_| Ok(()))?;
        }
    }
    Ok(())
}

/// calamine 可能读取任意扩展名的 XML 部件，凡内容像 XML 的条目都要校验。
fn is_xml_entry(name: &str, data: &[u8]) -> bool {
    if name.ends_with(".xml") || name.ends_with(".rels") {
        return true;
    }
    let body = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    if body.starts_with(&[0xFF, 0xFE]) || body.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    body.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<')
}

fn slide_entries(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<Vec<(u32, usize)>, ParseError> {
    let mut slides = Vec::new();
    for i in 0..archive.len() {
        let name = archive
            .name_for_index(i)
            .ok_or_else(|| ParseError::Corrupt("压缩包条目无效".into()))?
            .map_err(|e| ParseError::Corrupt(format!("压缩包条目名无效: {e}")))?;
        let Some(rest) = name
            .strip_prefix("ppt/slides/slide")
            .and_then(|s| s.strip_suffix(".xml"))
        else {
            continue;
        };
        if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let number: u32 = rest
            .parse()
            .map_err(|_| ParseError::Corrupt("幻灯片编号无效".into()))?;
        slides.push((number, i));
    }
    slides.sort_unstable_by_key(|&(number, _)| number);
    Ok(slides)
}

// ---------- DOCX ----------

#[derive(Default)]
struct Table {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    cell: Option<String>,
}

#[derive(Default)]
struct DocxBuilder {
    blocks: Vec<String>,
    warnings: Vec<String>,
    title: Option<String>,
    tables: Vec<Table>,
    paras: Vec<(String, Option<String>)>,
    in_text: usize,
    drawing_depth: usize,
}

impl DocxBuilder {
    fn on_event(&mut self, event: Event<'_>) -> Result<(), ParseError> {
        match event {
            Event::Start(e) => self.on_start(&e),
            Event::Empty(e) => self.on_empty(&e),
            Event::End(e) => self.on_end(e.local_name().into_inner()),
            Event::Text(e) => {
                if self.drawing_depth == 0 && self.in_text > 0 {
                    if let Some((text, _)) = self.paras.last_mut() {
                        text.push_str(&e.xml10_content());
                    }
                }
                Ok(())
            }
            Event::CData(e) => {
                if self.drawing_depth == 0 && self.in_text > 0 {
                    if let Some((text, _)) = self.paras.last_mut() {
                        text.push_str(&e.into_inner());
                    }
                }
                Ok(())
            }
            Event::GeneralRef(r) => {
                if self.drawing_depth == 0 && self.in_text > 0 {
                    if let Some(c) = resolve_ref(&r)? {
                        if let Some((text, _)) = self.paras.last_mut() {
                            text.push(c);
                        }
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn on_start(&mut self, e: &BytesStart<'_>) -> Result<(), ParseError> {
        let tag = tag_name(e);
        if tag == "drawing" {
            self.warn_drawing();
            self.drawing_depth += 1;
            return Ok(());
        }
        if self.drawing_depth > 0 {
            return Ok(());
        }
        match tag {
            "p" => self.paras.push((String::new(), None)),
            "pStyle" => self.set_style(e)?,
            "t" => self.in_text += 1,
            "tbl" => self.tables.push(Table::default()),
            "tr" => {
                if let Some(t) = self.tables.last_mut() {
                    t.row.clear();
                }
            }
            "tc" => {
                if let Some(t) = self.tables.last_mut() {
                    t.cell = Some(String::new());
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn on_empty(&mut self, e: &BytesStart<'_>) -> Result<(), ParseError> {
        if self.drawing_depth > 0 {
            return Ok(());
        }
        match tag_name(e) {
            "drawing" => self.warn_drawing(),
            "pStyle" => self.set_style(e)?,
            "tab" | "br" => {
                if let Some((text, _)) = self.paras.last_mut() {
                    text.push(' ');
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn on_end(&mut self, tag: &str) -> Result<(), ParseError> {
        if tag == "drawing" {
            self.drawing_depth = self.drawing_depth.saturating_sub(1);
            return Ok(());
        }
        if self.drawing_depth > 0 {
            return Ok(());
        }
        match tag {
            "p" => {
                if let Some((text, style)) = self.paras.pop() {
                    self.finish_paragraph(text, style.as_deref());
                }
            }
            "t" => self.in_text = self.in_text.saturating_sub(1),
            "tc" => {
                if let Some(t) = self.tables.last_mut() {
                    if let Some(cell) = t.cell.take() {
                        t.row.push(cell.trim().to_string());
                    }
                }
            }
            "tr" => {
                if let Some(t) = self.tables.last_mut() {
                    let row = std::mem::take(&mut t.row);
                    if row.iter().any(|c| !c.is_empty()) {
                        t.rows.push(row);
                    }
                }
            }
            "tbl" => {
                let Some(t) = self.tables.pop() else {
                    return Ok(());
                };
                let md = render_table(&t.rows);
                if md.is_empty() {
                    return Ok(());
                }
                if let Some(parent) = self.tables.last_mut() {
                    if let Some(cell) = parent.cell.as_mut() {
                        if !cell.is_empty() {
                            cell.push(' ');
                        }
                        cell.push_str(&md.replace('\n', " "));
                        return Ok(());
                    }
                }
                self.blocks.push(md);
            }
            _ => {}
        }
        Ok(())
    }

    fn warn_drawing(&mut self) {
        const MSG: &str = "已忽略图片/绘图内容";
        if !self.warnings.iter().any(|w| w == MSG) {
            self.warnings.push(MSG.to_string());
        }
    }

    fn set_style(&mut self, e: &BytesStart<'_>) -> Result<(), ParseError> {
        if let Some(style) = attr_val(e, "val")? {
            if let Some((_, current)) = self.paras.last_mut() {
                *current = Some(style);
            }
        }
        Ok(())
    }

    fn finish_paragraph(&mut self, text: String, style: Option<&str>) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if let Some(table) = self.tables.last_mut() {
            if let Some(cell) = table.cell.as_mut() {
                if !cell.is_empty() {
                    cell.push(' ');
                }
                cell.push_str(text);
                return;
            }
        }
        if let Some(level) = style.and_then(heading_level) {
            if self.title.is_none() {
                self.title = Some(text.to_string());
            }
            self.blocks.push(format!("{} {}", "#".repeat(level), text));
        } else {
            self.blocks.push(text.to_string());
        }
    }
}

fn heading_level(style: &str) -> Option<usize> {
    let rest = style
        .trim()
        .strip_prefix("Heading")
        .or_else(|| style.trim().strip_prefix("标题"))?;
    let level = rest
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=6).contains(n))
        .unwrap_or(1);
    Some(level)
}

// ---------- Markdown 表格 ----------

fn render_table(rows: &[Vec<String>]) -> String {
    let rows: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| {
            let end = row
                .iter()
                .rposition(|c| !c.is_empty())
                .map(|i| i + 1)
                .unwrap_or(0);
            row[..end].iter().map(String::as_str).collect()
        })
        .filter(|row: &Vec<&str>| !row.is_empty())
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        out.push('|');
        for c in 0..cols {
            let cell = row.get(c).copied().unwrap_or("");
            out.push(' ');
            out.push_str(&escape_cell(cell));
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            for _ in 0..cols {
                out.push_str(" --- |");
            }
            out.push('\n');
        }
    }
    out.trim_end().to_string()
}

fn escape_cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\n', '\r'], " ")
}

// ---------- XLSX 单元格 ----------

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => {
            if dt.is_duration() {
                dt.as_f64().to_string()
            } else {
                let (y, m, d, _, _, _, _) = dt.to_ymd_hms_milli();
                format!("{y:04}-{m:02}-{d:02}")
            }
        }
        Data::DateTimeIso(s) => s.chars().take(10).collect(),
        Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("#{e}"),
    }
}
