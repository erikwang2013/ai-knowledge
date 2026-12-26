//! HTML 解析：提取标题与正文，转为 Markdown。

use scraper::{Html, Selector};

use super::{ParseError, ParsedDoc};

const DROP_TAGS: &str = "script, style, nav, header, footer, noscript";

/// 解析 HTML 字节；非法 UTF-8 以替换字符容错解码。
pub fn parse_html(bytes: &[u8]) -> Result<ParsedDoc, ParseError> {
    if bytes.is_empty() {
        return Ok(ParsedDoc::default());
    }
    let (decoded, _, _) = encoding_rs::UTF_8.decode(bytes);
    let doc = Html::parse_document(&decoded);
    let sel = |s: &str| Selector::parse(s).expect("静态选择器有效且合法");

    let title = doc
        .select(&sel("title"))
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
        .filter(|t| !t.is_empty());

    let ids: Vec<_> = doc.select(&sel(DROP_TAGS)).map(|el| el.id()).collect();
    let mut doc = doc;
    for id in ids {
        if let Some(mut node) = doc.tree.get_mut(id) {
            node.detach();
        }
    }

    let content = ["article", "main", "body"]
        .iter()
        .find_map(|s| doc.select(&sel(s)).next());
    let Some(content) = content else {
        return Ok(ParsedDoc {
            title,
            ..ParsedDoc::default()
        });
    };
    let inner = content.inner_html();
    let markdown = html2text::from_read(inner.as_bytes(), 80)
        .map_err(|e| ParseError::Corrupt(format!("HTML 转换失败: {e}")))?
        .trim()
        .to_string();
    Ok(ParsedDoc {
        markdown,
        title,
        warnings: Vec::new(),
    })
}
