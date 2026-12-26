//! OOXML 共用底层：受限 zip 读取与安全 XML 事件循环。

use std::io::{Cursor, Read};

use quick_xml::Reader as XmlReader;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::ParseError;

const MAX_ZIP_ENTRIES: usize = 500;
const MAX_UNCOMPRESSED: u64 = 64 * 1024 * 1024;
const MAX_XML_DEPTH: usize = 256;
const MAX_XML_NODES: usize = 2_000_000;
const MAX_XML_ATTRS: usize = 2_000_000;

/// 打开 zip 并校验条目数与声明的未压缩总大小。
pub(super) fn open_zip(bytes: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>, ParseError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| ParseError::Corrupt(format!("压缩包损坏: {e}")))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(ParseError::Corrupt("压缩包条目过多".into()));
    }
    let mut declared = 0u64;
    for i in 0..archive.len() {
        let file = archive
            .by_index_raw(i)
            .map_err(|e| ParseError::Corrupt(format!("压缩包条目无效: {e}")))?;
        declared = declared.saturating_add(file.size());
        if declared > MAX_UNCOMPRESSED {
            return Err(ParseError::Corrupt("压缩包解压后过大".into()));
        }
    }
    Ok(archive)
}

/// 解压单个条目，累计实际未压缩字节数并在超过上限时立即失败。
pub(super) fn read_index(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    index: usize,
    total: &mut u64,
) -> Result<Vec<u8>, ParseError> {
    let mut file = archive
        .by_index(index)
        .map_err(|e| ParseError::Corrupt(format!("压缩包条目无效: {e}")))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = file
            .read(&mut chunk)
            .map_err(|e| ParseError::Corrupt(format!("解压失败: {e}")))?;
        if n == 0 {
            break;
        }
        *total = total.saturating_add(n as u64);
        if *total > MAX_UNCOMPRESSED {
            return Err(ParseError::Corrupt("压缩包解压后过大".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(buf)
}

pub(super) fn read_part(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    total: &mut u64,
) -> Result<String, ParseError> {
    let index = archive
        .index_for_name(name)
        .ok_or_else(|| ParseError::Corrupt(format!("缺少 {name}")))?;
    let data = read_index(archive, index, total)?;
    String::from_utf8(data).map_err(|_| ParseError::Corrupt(format!("{name} 不是合法 UTF-8")))
}

/// 拒绝 DTD / 实体声明：不做任何 DTD 解析与实体展开。
fn has_forbidden_dtd(xml: &str) -> bool {
    let bytes = xml.as_bytes();
    [b"<!doctype".as_slice(), b"<!entity".as_slice()]
        .iter()
        .any(|needle| {
            bytes
                .windows(needle.len())
                .any(|w| w.eq_ignore_ascii_case(needle))
        })
}

pub(super) fn resolve_ref(name: &str) -> Result<Option<char>, ParseError> {
    let ch = match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "apos" => Some('\''),
        "quot" => Some('"'),
        _ if name.starts_with("#x") || name.starts_with("#X") => {
            u32::from_str_radix(&name[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        _ if name.starts_with('#') => name[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    };
    match ch {
        Some(c) => Ok(Some(c)),
        None if name.starts_with('#') => Err(ParseError::Corrupt("XML 字符引用无效".into())),
        None => Err(ParseError::Corrupt("XML 包含未知实体引用".into())),
    }
}

fn check_budget(
    nodes: &mut usize,
    attrs: &mut usize,
    e: &BytesStart<'_>,
) -> Result<(), ParseError> {
    *nodes += 1;
    if *nodes > MAX_XML_NODES {
        return Err(ParseError::Corrupt("XML 节点过多".into()));
    }
    for attr in e.attributes() {
        attr.map_err(|err| ParseError::Corrupt(format!("XML 属性无效: {err}")))?;
        *attrs += 1;
        if *attrs > MAX_XML_ATTRS {
            return Err(ParseError::Corrupt("XML 属性过多".into()));
        }
    }
    Ok(())
}

/// 带安全限额的 quick-xml 事件循环：拒绝 DTD、限制深度/节点/属性，未知实体报错。
pub(super) fn for_each_event(
    xml: &str,
    mut on_event: impl FnMut(Event<'_>) -> Result<(), ParseError>,
) -> Result<(), ParseError> {
    if has_forbidden_dtd(xml) {
        return Err(ParseError::Corrupt("XML 包含不安全的 DTD 声明".into()));
    }
    let mut reader = XmlReader::from_str(xml);
    let mut depth = 0usize;
    let mut nodes = 0usize;
    let mut attrs = 0usize;
    loop {
        let event = reader
            .read_event()
            .map_err(|e| ParseError::Corrupt(format!("XML 解析失败: {e}")))?;
        match &event {
            Event::Start(e) => {
                depth += 1;
                if depth > MAX_XML_DEPTH {
                    return Err(ParseError::Corrupt("XML 嵌套过深".into()));
                }
                check_budget(&mut nodes, &mut attrs, e)?;
            }
            Event::Empty(e) => check_budget(&mut nodes, &mut attrs, e)?,
            Event::End(_) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| ParseError::Corrupt("XML 标签不匹配".into()))?;
            }
            Event::DocType(_) => {
                return Err(ParseError::Corrupt("XML 包含不安全的 DTD 声明".into()));
            }
            Event::GeneralRef(r) => {
                resolve_ref(&r)?;
            }
            Event::Eof => {
                if depth != 0 {
                    return Err(ParseError::Corrupt("XML 标签未闭合".into()));
                }
                break;
            }
            _ => {}
        }
        on_event(event)?;
    }
    Ok(())
}

pub(super) fn tag_name<'a>(e: &'a BytesStart<'_>) -> &'a str {
    e.local_name().into_inner()
}

pub(super) fn attr_val(e: &BytesStart<'_>, local: &str) -> Result<Option<String>, ParseError> {
    for attr in e.attributes() {
        let attr = attr.map_err(|err| ParseError::Corrupt(format!("XML 属性无效: {err}")))?;
        if attr.key.local_name().into_inner() == local {
            let value = attr
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|err| ParseError::Corrupt(format!("XML 属性无效: {err}")))?;
            return Ok(Some(value.into_owned()));
        }
    }
    Ok(None)
}
