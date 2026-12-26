//! Token 估算与结构化分块。

use serde::{Deserialize, Serialize};

/// 分块策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChunkStrategy {
    Structural,
    Qa,
}

/// 分块配置；默认值来自 `[rag]`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChunkConfig {
    pub target_tokens: usize,
    pub overlap_tokens: usize,
    pub min_tokens: usize,
    pub max_tokens: usize,
    pub strategy: ChunkStrategy,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            target_tokens: 500,
            overlap_tokens: 50,
            min_tokens: 100,
            max_tokens: 1000,
            strategy: ChunkStrategy::Structural,
        }
    }
}

impl ChunkConfig {
    /// 校验交叉约束：min ≥ 1、min ≤ target ≤ max、overlap < target。
    pub fn validate(&self) -> Result<(), String> {
        if self.min_tokens < 1 {
            return Err("min_tokens 必须 >= 1".to_string());
        }
        if self.min_tokens > self.target_tokens {
            return Err(format!(
                "min_tokens ({}) 不能大于 target_tokens ({})",
                self.min_tokens, self.target_tokens
            ));
        }
        if self.target_tokens > self.max_tokens {
            return Err(format!(
                "target_tokens ({}) 不能大于 max_tokens ({})",
                self.target_tokens, self.max_tokens
            ));
        }
        if self.overlap_tokens >= self.target_tokens {
            return Err(format!(
                "overlap_tokens ({}) 必须小于 target_tokens ({})",
                self.overlap_tokens, self.target_tokens
            ));
        }
        Ok(())
    }
}

/// 分块结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub ordinal: usize,
    pub content: String,
    pub heading_path: String,
    pub token_count: usize,
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
    )
}

/// 预估 token 数：CJK 每字 1 token，其余字符累计后每 4 个 1 token（向上取整）。
pub fn estimate_tokens(text: &str) -> usize {
    let (mut cjk, mut other) = (0usize, 0usize);
    for c in text.chars() {
        if is_cjk(c) {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    cjk + other.div_ceil(4)
}

/// 按 Markdown 结构分块：维护标题路径，表格整块保留，段落贪心装窗并携带重叠。
pub fn chunk_document(md: &str, cfg: &ChunkConfig) -> Vec<Chunk> {
    let mut chunks: Vec<Chunk> = Vec::new();
    for section in split_sections(md) {
        let mut units: Vec<String> = Vec::new();
        for block in section.blocks {
            match block {
                Block::Paragraph(text) => {
                    if estimate_tokens(&text) > cfg.max_tokens {
                        units.extend(split_oversized(&text, cfg));
                    } else {
                        units.push(text);
                    }
                }
                Block::Table(text) => {
                    if estimate_tokens(&text) > cfg.max_tokens {
                        units.extend(split_table(&text, cfg));
                    } else {
                        units.push(text);
                    }
                }
            }
        }
        for content in pack_units(&units, cfg) {
            let content = content.trim().to_string();
            if content.is_empty() {
                continue;
            }
            let token_count = estimate_tokens(&content);
            chunks.push(Chunk {
                ordinal: chunks.len(),
                content,
                heading_path: section.heading_path.clone(),
                token_count,
            });
        }
    }
    chunks
}

/// QA 单块：`heading_path` 为问题，内容包含问题与答案。
pub fn chunk_qa(question: &str, answer: &str) -> Vec<Chunk> {
    let content = format!("问题：{question}\n答案：{answer}");
    let token_count = estimate_tokens(&content);
    vec![Chunk {
        ordinal: 0,
        content,
        heading_path: question.to_string(),
        token_count,
    }]
}

enum Block {
    Paragraph(String),
    Table(String),
}

struct Section {
    heading_path: String,
    blocks: Vec<Block>,
}

fn split_sections(md: &str) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut table: Vec<String> = Vec::new();

    for line in md.lines() {
        if line.trim().is_empty() {
            flush_para(&mut para, &mut blocks);
            flush_table(&mut table, &mut blocks);
        } else if line.trim_start().starts_with('|') {
            flush_para(&mut para, &mut blocks);
            table.push(line.trim().to_string());
        } else if let Some((level, title)) = parse_heading(line) {
            flush_para(&mut para, &mut blocks);
            flush_table(&mut table, &mut blocks);
            flush_section(&path, &mut blocks, &mut sections);
            while path.last().is_some_and(|(l, _)| *l >= level) {
                path.pop();
            }
            path.push((level, title.to_string()));
        } else {
            flush_table(&mut table, &mut blocks);
            para.push(line.trim_end().to_string());
        }
    }
    flush_para(&mut para, &mut blocks);
    flush_table(&mut table, &mut blocks);
    flush_section(&path, &mut blocks, &mut sections);
    sections
}

fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim();
    let level = trimmed.bytes().take_while(|b| *b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &trimmed[level..];
    if rest.is_empty() {
        Some((level, ""))
    } else if rest.starts_with(' ') || rest.starts_with('\t') {
        Some((level, rest.trim()))
    } else {
        None
    }
}

fn flush_para(para: &mut Vec<String>, blocks: &mut Vec<Block>) {
    if para.is_empty() {
        return;
    }
    let text = para.join("\n");
    let text = text.trim();
    if !text.is_empty() {
        blocks.push(Block::Paragraph(text.to_string()));
    }
    para.clear();
}

fn flush_table(table: &mut Vec<String>, blocks: &mut Vec<Block>) {
    if !table.is_empty() {
        blocks.push(Block::Table(table.join("\n")));
        table.clear();
    }
}

fn flush_section(path: &[(usize, String)], blocks: &mut Vec<Block>, sections: &mut Vec<Section>) {
    if blocks.is_empty() {
        return;
    }
    let heading_path = path
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join(" > ");
    sections.push(Section {
        heading_path,
        blocks: std::mem::take(blocks),
    });
}

/// 段落贪心装窗到 `target_tokens`；窗尾总 token ≤ `overlap_tokens` 的段落带入下一窗。
fn pack_units(units: &[String], cfg: &ChunkConfig) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut carry: Vec<&str> = Vec::new();
    while start < units.len() {
        let next = units[start].as_str();
        while !carry.is_empty() {
            let mut cand = carry.clone();
            cand.push(next);
            if estimate_tokens(&cand.join("\n\n")) <= cfg.target_tokens {
                break;
            }
            carry.remove(0);
        }
        let mut window: Vec<&str> = std::mem::take(&mut carry);
        let mut end = start;
        while end < units.len() {
            let mut cand = window.clone();
            cand.push(units[end].as_str());
            if !window.is_empty() && estimate_tokens(&cand.join("\n\n")) > cfg.target_tokens {
                break;
            }
            window = cand;
            end += 1;
        }
        out.push(window.join("\n\n"));
        let mut next_carry: Vec<&str> = Vec::new();
        for unit in window.iter().rev() {
            let mut cand = vec![*unit];
            cand.extend(next_carry.iter().copied());
            if estimate_tokens(&cand.join("\n\n")) > cfg.overlap_tokens {
                break;
            }
            next_carry = cand;
        }
        carry = next_carry;
        start = end;
    }
    out
}

/// 单段超长：先按句末标点切分，单句仍超限时按字符硬切。
fn split_oversized(text: &str, cfg: &ChunkConfig) -> Vec<String> {
    let limit = cfg.max_tokens.max(1);
    let mut pieces = Vec::new();
    let mut cur = String::new();
    for sent in split_sentences(text) {
        if estimate_tokens(&sent) > limit {
            let tail = std::mem::take(&mut cur);
            let tail = tail.trim();
            if !tail.is_empty() {
                pieces.push(tail.to_string());
            }
            for piece in hard_split(&sent, limit) {
                let piece = piece.trim();
                if !piece.is_empty() {
                    pieces.push(piece.to_string());
                }
            }
            continue;
        }
        let mut cand = cur.clone();
        cand.push_str(&sent);
        if !cur.is_empty() && estimate_tokens(&cand) > limit {
            let tail = std::mem::take(&mut cur);
            pieces.push(tail.trim().to_string());
            cur = sent;
        } else {
            cur = cand;
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() {
        pieces.push(tail.to_string());
    }
    pieces.retain(|p| !p.is_empty());
    pieces
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        cur.push(ch);
        if matches!(ch, '。' | '！' | '？' | '.' | '!' | '?' | '\n') {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 按字符硬切，保证每片预估 token ≤ `limit`。
fn hard_split(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    let mut pieces = Vec::new();
    let mut cur = String::new();
    let (mut cjk, mut other) = (0usize, 0usize);
    for ch in text.chars() {
        let is = is_cjk(ch);
        let ncjk = cjk + usize::from(is);
        let nother = other + usize::from(!is);
        if !cur.is_empty() && ncjk + nother.div_ceil(4) > limit {
            pieces.push(std::mem::take(&mut cur));
            cjk = usize::from(is);
            other = usize::from(!is);
        } else {
            cjk = ncjk;
            other = nother;
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        pieces.push(cur);
    }
    pieces
}

/// 超长表格按行切分，每片前重复表头两行（表头 + 分隔行）。
fn split_table(table: &str, cfg: &ChunkConfig) -> Vec<String> {
    let lines: Vec<&str> = table.lines().collect();
    if lines.len() <= 2 {
        return vec![table.to_string()];
    }
    let header = format!("{}\n{}", lines[0], lines[1]);
    let limit = cfg.max_tokens.max(1);
    let mut parts: Vec<String> = Vec::new();
    let mut cur = header.clone();
    let mut has_rows = false;
    for row in &lines[2..] {
        let cand = format!("{cur}\n{row}");
        if estimate_tokens(&cand) <= limit {
            cur = cand;
            has_rows = true;
            continue;
        }
        if has_rows {
            parts.push(std::mem::take(&mut cur));
            cur = header.clone();
            has_rows = false;
            let cand = format!("{cur}\n{row}");
            if estimate_tokens(&cand) <= limit {
                cur = cand;
                has_rows = true;
                continue;
            }
        }
        // 表头 + 单行仍超限：把该行硬切，每片重复表头
        let row_limit = limit.saturating_sub(estimate_tokens(&header)).max(1);
        for piece in hard_split(row, row_limit) {
            parts.push(format!("{header}\n{piece}"));
        }
    }
    if has_rows {
        parts.push(cur);
    }
    parts
}
