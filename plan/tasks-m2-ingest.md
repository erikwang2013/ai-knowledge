# M2 知识提交与入库 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 知识能从四种入口提交进来，经 Redis Streams 异步完成解析 → 分块 → 嵌入 → Qdrant 索引；组织管理员能看/改分块、做检索测试；Flutter 客户端完成知识库与提交知识页面。

**Architecture:** `ai_core` 承担解析/分块/稀疏/RRF 纯逻辑；`ai_index` 封装对象存储与 Qdrant REST；`ai_llm` 先实现 embedding；`ai_store` 增加知识模型与表；`ai_worker` 库提供队列与流水线；`admin` 增加 `/api/v1/app` 知识接口与 `job_queue` 入队；Flutter 增加知识库相关页面与 aetherupload 分片客户端。

**Tech Stack:** Rust 2024 · `pdf-extract` · `calamine` · `zip` + `quick-xml` · `scraper` + `html2text` · `csv` · `jieba-rs` · `xxhash-rust` · `redis`（Streams）· `reqwest` · `aetherupload-rust` · Flutter（dio / file_picker / crypto）。

**Spec:** `docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`

**继承：** 全局约束与 Review Focus 见 [development-plan.md](development-plan.md)；跨任务契约见 §3（SSE 不在本里程碑；本里程碑的检索测试不启用 rerank / 改写）。

---

### Task M2-1: `ai_core` Token 估算与分块器

**Files:**
- Modify: `crates/ai_core/Cargo.toml`
- Create: `crates/ai_core/src/chunk.rs`
- Modify: `crates/ai_core/src/lib.rs`（`pub mod chunk;`）
- Create: `crates/ai_core/tests/chunk.rs`

**Interfaces:**
- Consumes: —
- Produces: `chunk::{ChunkStrategy, ChunkConfig, Chunk, estimate_tokens, chunk_document, chunk_qa}`，字段与签名见 [development-plan.md](development-plan.md) §3.4；`ChunkConfig` 实现 `Default`（`target_tokens=500, overlap_tokens=50, min_tokens=100, max_tokens=1000, strategy=Structural`）与 `Serialize/Deserialize`；`ChunkConfig::validate(&self) -> Result<(), String>` 校验交叉约束（`min_tokens >= 1`、`min_tokens <= target_tokens <= max_tokens`、`overlap_tokens < target_tokens`），M1-2 / M2-10 复用。

- [ ] **Step 1: 写失败测试 `crates/ai_core/tests/chunk.rs`**

```rust
use ai_core::chunk::{chunk_document, chunk_qa, estimate_tokens, ChunkConfig, ChunkStrategy};

#[test]
fn estimate_tokens_cjk_and_latin() {
    assert_eq!(estimate_tokens("你好世界"), 4);
    assert_eq!(estimate_tokens("abcd"), 1);
    assert_eq!(estimate_tokens("abcde"), 2);
    assert_eq!(estimate_tokens(""), 0);
    assert_eq!(estimate_tokens("你好 world"), 2 + 2);
}

#[test]
fn structural_chunks_keep_heading_path() {
    let md = "# 总则\n\n第一条 内容甲。\n\n## 细则\n\n第二条 内容乙。";
    let cfg = ChunkConfig { min_tokens: 1, ..ChunkConfig::default() };
    let chunks = chunk_document(md, &cfg);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].heading_path, "总则");
    assert_eq!(chunks[1].heading_path, "总则 > 细则");
    assert!(chunks[0].content.contains("内容甲"));
    assert_eq!(chunks[0].ordinal, 0);
    assert_eq!(chunks[1].ordinal, 1);
}

#[test]
fn long_section_splits_with_overlap_and_respects_max() {
    let para = |i: usize| format!("段落{i}。{}", "内容".repeat(40)); // 每段约 80+ token
    let md = format!("# A\n\n{}", (0..12).map(para).collect::<Vec<_>>().join("\n\n"));
    let cfg = ChunkConfig { target_tokens: 200, overlap_tokens: 100, min_tokens: 50, max_tokens: 250, strategy: ChunkStrategy::Structural };
    let chunks = chunk_document(&md, &cfg);
    assert!(chunks.len() >= 3);
    for c in &chunks {
        assert!(c.token_count <= cfg.max_tokens, "chunk {} 超长: {}", c.ordinal, c.token_count);
        assert!(c.token_count >= cfg.min_tokens);
    }
    // 相邻块存在重叠：前一块的最后一段出现在后一块里
    let tail = chunks[0].content.rsplit("段落").next().unwrap();
    assert!(chunks[1].content.contains(&format!("段落{tail}")), "应包含前块尾段作为重叠");
}

#[test]
fn table_is_kept_whole_and_oversized_table_repeats_header() {
    let table = "| 列A | 列B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |";
    let md = format!("# T\n\n前文。\n\n{table}\n\n后文。");
    let cfg = ChunkConfig { target_tokens: 400, overlap_tokens: 0, min_tokens: 1, max_tokens: 500, strategy: ChunkStrategy::Structural };
    let chunks = chunk_document(&md, &cfg);
    assert!(chunks.iter().any(|c| c.content.contains("| 列A | 列B |") && c.content.contains("| 3 | 4 |")), "表格应完整保留在同一块");

    let big = format!("# T\n\n| 列A | 列B |\n| --- | --- |\n{}", (0..40).map(|i| format!("| {i} | x |")).collect::<Vec<_>>().join("\n"));
    let cfg = ChunkConfig { target_tokens: 60, overlap_tokens: 0, min_tokens: 1, max_tokens: 80, strategy: ChunkStrategy::Structural };
    let parts = chunk_document(&big, &cfg);
    assert!(parts.len() > 1);
    assert!(parts.iter().all(|c| c.content.contains("| 列A | 列B |")), "拆表时每块都要带表头");
}

#[test]
fn qa_chunk_is_single_block() {
    let cs = chunk_qa("什么是 RAG？", "RAG 是检索增强生成。");
    assert_eq!(cs.len(), 1);
    assert_eq!(cs[0].heading_path, "什么是 RAG？");
    assert!(cs[0].content.contains("什么是 RAG？") && cs[0].content.contains("检索增强生成"));
}

#[test]
fn empty_or_whitespace_document_yields_no_chunks() {
    let cfg = ChunkConfig::default();
    assert!(chunk_document("   \n\n", &cfg).is_empty());
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_core --test chunk`
Expected: 编译失败（模块不存在）。

- [ ] **Step 3: 实现 `chunk.rs`**

- `estimate_tokens`：CJK 字符（`0x4E00..=0x9FFF`、`0x3400..=0x4DBF`、`0x3040..=0x30FF`、`0xAC00..=0xD7AF`、`0xF900..=0xFAFF`）每字 1 token；其余字符累计后 `ceil(n/4)`。
- `chunk_document`：先按 Markdown 标题（`#`~`######`）切节并维护 `heading_path`（`" > "` 连接）；节内把连续 `|` 开头的行视为一个表格块（块内不切）；段落为单位按预估 token 贪心装窗到 `target_tokens`，超过 `max_tokens` 时强制切（单段超长按句末标点 `。！？.!?\n` 再按字符硬切）；相邻窗把尾部总 token ≤ `overlap_tokens` 的段落带入下一窗开头；空白内容不产出块；`token_count = estimate_tokens(content)`。
- `chunk_qa`：单块 `content = format!("问题：{q}\n答案：{a}")`，`heading_path = q`。
- 表格超 `max_tokens`：按行切，每个分块内容前重复表头两行（表头 + 分隔行）。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_core --test chunk`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_core
git commit -m "feat(ai_core): add token estimator and structure-aware chunkers"
```

---

### Task M2-2: `ai_core` 解析器（总入口 + Markdown / 文本 / HTML / CSV）

**Files:**
- Create: `crates/ai_core/src/parse/mod.rs`、`crates/ai_core/src/parse/text.rs`、`crates/ai_core/src/parse/html.rs`
- Modify: `crates/ai_core/Cargo.toml`（加 `scraper`、`html2text`、`csv`、`encoding_rs`）
- Modify: `crates/ai_core/src/lib.rs`（`pub mod parse;`）
- Create: `crates/ai_core/tests/parse_text.rs`

**Interfaces:**
- Consumes: —
- Produces: `parse::{SourceKind, ParsedDoc, ParseError, parse_bytes, kind_from_filename}`；`parse_bytes` 对 `Markdown | Text | Html | Csv` 可用；`Docx | Xlsx | Pptx` 在 M2-3 接入、`Pdf` 在 M2-4 接入（M2-2 中对未接入类型返回 `ParseError::Unsupported("尚未支持")`，后续任务替换实现）。
- `kind_from_filename(name, mime) -> Option<SourceKind>`：按扩展名（pdf/docx/xlsx/pptx/md/markdown/txt/html/htm/csv）优先，其次 mime（`application/pdf`、`text/markdown`、`text/plain`、`text/html`、`text/csv` 等），未知返回 `None`。

- [ ] **Step 1: 写失败测试 `crates/ai_core/tests/parse_text.rs`**

```rust
use ai_core::parse::{kind_from_filename, parse_bytes, ParseError, SourceKind};

#[test]
fn kind_detection_prefers_extension_then_mime() {
    assert_eq!(kind_from_filename("a.PDF", "application/octet-stream"), Some(SourceKind::Pdf));
    assert_eq!(kind_from_filename("a.md", ""), Some(SourceKind::Markdown));
    assert_eq!(kind_from_filename("noext", "text/html; charset=utf-8"), Some(SourceKind::Html));
    assert_eq!(kind_from_filename("a.bin", "application/octet-stream"), None);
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
    assert!(!d.markdown.contains("alert(1)") && !d.markdown.contains("导航菜单") && !d.markdown.contains("页脚"));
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
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_core --test parse_text`
Expected: 编译失败。

- [ ] **Step 3: 实现解析模块**

- `parse/mod.rs`：`SourceKind`（`Serialize, Deserialize, PartialEq, Eq, Debug, Clone, Copy`，小写序列化）、`ParsedDoc { markdown, title, warnings }`、`ParseError { NeedsOcr, Unsupported(String), Corrupt(String) }`（`thiserror::Error` 实现可读中文 `Display`）、`parse_bytes(kind, bytes)` 分派。
- `text.rs`：UTF-8 解码（失败 → `Corrupt("不是有效的 UTF-8 文本")`）、去 BOM、`\r\n`/`\r` → `\n`；CSV 用 `csv` crate 解析为记录（首行为表头），渲染 Markdown 表格：单元格内 `|` 转义为 `\|`、换行替换为空格；空文件 → 空 markdown。
- `html.rs`：`scraper` 解析；标题取 `<title>` 文本；删除 `script/style/nav/header/footer/noscript` 节点；正文优先 `<article>` → `<main>` → `<body>`；用 `html2text` 转 Markdown；HTML 为空 → 空 markdown。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_core --test parse_text`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_core
git commit -m "feat(ai_core): add parse entry with text, html and csv extractors"
```

---

### Task M2-3: `ai_core` 解析器（DOCX / PPTX / XLSX）

**Files:**
- Create: `crates/ai_core/src/parse/office.rs`
- Create: `crates/ai_core/tests/fixtures/`（`sample.docx`、`sample.pptx`、`sample.xlsx` 三个小 fixture，可用 Python/office 工具生成一次后提交）
- Create: `crates/ai_core/tests/parse_office.rs`
- Modify: `crates/ai_core/Cargo.toml`（加 `zip`、`quick-xml`、`calamine`）
- Modify: `crates/ai_core/src/parse/mod.rs`（分派 `Docx | Pptx | Xlsx`）

**Interfaces:**
- Consumes: `parse::{ParsedDoc, ParseError, SourceKind}`（M2-2）。
- Produces: `parse::office::{parse_docx, parse_pptx, parse_xlsx}`（供 `parse_bytes` 内部分派）；**XML 安全（第十一轮复核）**：显式拒绝 / 剥离 `<!DOCTYPE` 与 `<!ENTITY`（不启用 DTD 与外部实体、禁止实体展开），限制 XML 嵌套深度与节点 / 属性总数；`calamine` 依赖的 XML 路径同样受控；恶意 fixture：`<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>` 不出现在输出且不读文件、billion laughs 快速失败且内存有界。

- [ ] **Step 1: 准备 fixtures 并写失败测试 `parse_office.rs`**

fixture 约定：
- `sample.docx`：一个标题（Heading 1「示例文档」）+ 一段正文「这是 Word 段落」+ 一个 2×2 表格（含「单元格A」）。
- `sample.pptx`：两页幻灯片，文本分别含「第一页要点」「第二页要点」。
- `sample.xlsx`：工作表 `Sheet1`，首行 `名称|数量`，数据行 `苹果|3`。
- 恶意 fixtures：`xxe.docx`（含外部实体 DOCTYPE）、`billion.xlsx`（实体膨胀）或等价构造，断言解析安全拒绝 / 剥离且不读取本地文件。

```rust
use ai_core::parse::{parse_bytes, ParseError, SourceKind};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{}", env!("CARGO_MANIFEST_DIR"), name)).unwrap()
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
            w.start_file(format!("f{i}.txt"), zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, b"x").unwrap();
        }
        w.finish().unwrap();
    }
    let r = parse_bytes(SourceKind::Docx, buf.get_ref());
    assert!(matches!(r, Err(ParseError::Corrupt(_))), "条目过多应判 Corrupt: {r:?}");
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_core --test parse_office`
Expected: FAIL。

- [ ] **Step 3: 实现 office 解析**

- DOCX：`zip::ZipArchive` 读 `word/document.xml`；`quick-xml` 事件流：`w:p` 为段落，段内收集 `w:t` 文本，`w:pStyle w:val` 以 `Heading` 或 `标题` 开头时按级别前缀 `#`（1→`#`，2→`##`…）；`w:tbl` → `w:tr` → `w:tc` 渲染 Markdown 表格（首行表头），单元格文本拼接段内 `w:t`；跳过 `w:drawing`（图片 v1 忽略，写入 `warnings`）。
- PPTX：按 `ppt/slides/slide(\d+).xml` 数字排序；每页输出 `## 幻灯片 N` 后按段落拼接 `a:t` 文本。
- XLSX：`calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes))`；每个 sheet 输出 `## {sheet_name}` + Markdown 表格（首行表头，非字符串单元格转字符串，日期转 `YYYY-MM-DD`）。
- 所有 zip/XML/工作簿打开失败 → `ParseError::Corrupt(...)`。
- **压缩炸弹防护**：解析 zip 前先统计条目数（> 500 → `Corrupt("压缩包条目过多")`）并在解压读取时累计未压缩大小（> 64 MiB → `Corrupt("压缩包解压后过大")`）；单条目同样受限。测试用 501 个条目的内存 zip 验证（见 Step 1）。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_core --test parse_office`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_core
git commit -m "feat(ai_core): add docx, pptx and xlsx parsers"
```

---

### Task M2-4: `ai_core` 解析器（PDF 文本层 + NeedsOcr）

**Files:**
- Create: `crates/ai_core/src/parse/pdf.rs`
- Create: `crates/ai_core/tests/fixtures/sample.pdf`（一页文本 PDF，含「PDF 示例内容」）、`scanned.pdf`（合法 PDF 但无文本层，可用空白页）
- Create: `crates/ai_core/tests/parse_pdf.rs`
- Modify: `crates/ai_core/Cargo.toml`（加 `pdf-extract`）
- Modify: `crates/ai_core/src/parse/mod.rs`（分派 `Pdf`）

**Interfaces:**
- Consumes: `parse::{ParsedDoc, ParseError}`（M2-2）。
- Produces: `parse::pdf::parse_pdf(bytes) -> Result<ParsedDoc, ParseError>`；规则：提取文本有效内容（去空白后）少于 8 个字符 → `ParseError::NeedsOcr`；底层报错 → `ParseError::Corrupt`。

- [ ] **Step 1: 写失败测试 `parse_pdf.rs`**

```rust
use ai_core::parse::{parse_bytes, ParseError, SourceKind};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{}", env!("CARGO_MANIFEST_DIR"), name)).unwrap()
}

#[test]
fn text_pdf_extracts_content() {
    let d = parse_bytes(SourceKind::Pdf, &fixture("sample.pdf")).unwrap();
    assert!(d.markdown.contains("PDF 示例内容"), "{}", d.markdown);
}

#[test]
fn scanned_pdf_without_text_layer_needs_ocr() {
    let r = parse_bytes(SourceKind::Pdf, &fixture("scanned.pdf"));
    assert!(matches!(r, Err(ParseError::NeedsOcr)), "无文本层应返回 NeedsOcr，实际 {r:?}");
}

#[test]
fn garbage_pdf_is_corrupt() {
    let r = parse_bytes(SourceKind::Pdf, b"%PDF-1.4 broken");
    assert!(matches!(r, Err(ParseError::Corrupt(_))));
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_core --test parse_pdf`
Expected: FAIL。

- [ ] **Step 3: 实现 `pdf.rs`**

`pdf_extract::extract_text_from_mem(bytes)`：`Ok(text)` → 规整空白（折叠多空格、段落换行保留）、统计非空白字符；`< 8` → `NeedsOcr`；`Err(e)` → 若错误文本含 "password"/"encrypt" 归 `Unsupported("PDF 已加密")`，其余 `Corrupt(e.to_string())`。
- 资源边界（第六轮复核）：解析前检查 PDF 页数上限（`[rag] pdf_max_pages` 默认 2000，超出返回新增 `ParseError::TooLarge("PDF 页数超过上限")` → 文档 `failed` + 可读原因）；`ParseError` 在 M2-2 枚举中加 `TooLarge(String)` 变体；测试覆盖超页数用例。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_core --test parse_pdf`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_core
git commit -m "feat(ai_core): add pdf text parser with needs-ocr detection"
```

---

### Task M2-5: `ai_core` 稀疏向量编码、RRF 融合与 `RetrievalConfig`

**Files:**
- Create: `crates/ai_core/src/sparse.rs`、`crates/ai_core/src/fusion.rs`、`crates/ai_core/src/retrieval.rs`
- Modify: `crates/ai_core/src/lib.rs`
- Modify: `crates/ai_core/Cargo.toml`（加 `jieba-rs`、`xxhash-rust`（`xxh3`））
- Create: `crates/ai_core/tests/sparse_fusion.rs`

**Interfaces:**
- Consumes: —
- Produces:
  - `sparse::{SparseVector { pub indices: Vec<u32>, pub values: Vec<f32> }, sparse_encode(text: &str) -> SparseVector}`：`indices` 升序且唯一、`values > 0`。
  - `fusion::{Scored { pub chunk_id: i64, pub score: f32 }, rrf_merge(lists: &[Vec<Scored>], k: f32, weights: &[f32]) -> Vec<Scored>}`：按 `(chunk_id)` 累加 `weights[i] / (k + rank)`（rank 从 1 开始），按 score 降序、同分按 chunk_id 升序。
  - `retrieval::{RetrievalConfig, NoHitMode}`：字段与默认值见 [development-plan.md](development-plan.md) §3.3 `[rag]`；`NoHitMode` serde 小写（`strict` / `general`）；方法 `RetrievalConfig::from_json_or_default(&str) -> Self`（空串/`{}`/非法 → 默认）、`overlay(&self, patch: &serde_json::Value) -> Self`（只覆盖 patch 里出现的字段）、`validate(&self) -> Result<(), String>`（`top_k >= 1`、`rrf_k > 0`、权重非负且不同时为 0、`max_context_tokens > 0`；M1-2 / V11-E-08 复用）。

- [ ] **Step 1: 写失败测试 `crates/ai_core/tests/sparse_fusion.rs`**

```rust
use ai_core::fusion::{rrf_merge, Scored};
use ai_core::retrieval::{NoHitMode, RetrievalConfig};
use ai_core::sparse::sparse_encode;

#[test]
fn sparse_encode_is_deterministic_and_sorted() {
    let a = sparse_encode("知识库问答系统 based on RAG");
    let b = sparse_encode("知识库问答系统 based on RAG");
    assert_eq!(a.indices, b.indices);
    assert_eq!(a.values, b.values);
    assert!(!a.indices.is_empty());
    assert!(a.indices.windows(2).all(|w| w[0] < w[1]));
    assert!(a.values.iter().all(|v| *v > 0.0));
    assert_ne!(sparse_encode("完全不同").indices, a.indices);
}

#[test]
fn rrf_merge_sums_ranks_with_weights() {
    let dense = vec![Scored { chunk_id: 1, score: 0.9 }, Scored { chunk_id: 2, score: 0.5 }];
    let sparse = vec![Scored { chunk_id: 2, score: 3.0 }, Scored { chunk_id: 3, score: 1.0 }];
    let out = rrf_merge(&[dense, sparse], 60.0, &[1.0, 1.0]);
    // 1: 1/61 ; 2: 1/62 + 1/61 ; 3: 1/62
    assert_eq!(out[0].chunk_id, 2);
    let s2 = 1.0 / 62.0 + 1.0 / 61.0;
    assert!((out[0].score - s2).abs() < 1e-6);
    assert_eq!(out[1].chunk_id, 1);
    assert_eq!(out[2].chunk_id, 3);
}

#[test]
fn rrf_weights_change_order() {
    let dense = vec![Scored { chunk_id: 1, score: 0.9 }];
    let sparse = vec![Scored { chunk_id: 2, score: 3.0 }];
    let out = rrf_merge(&[dense, sparse], 60.0, &[0.1, 1.0]);
    assert_eq!(out[0].chunk_id, 2);
}

#[test]
fn retrieval_config_defaults_and_overlay() {
    let cfg = RetrievalConfig::default();
    assert_eq!(cfg.top_k, 6);
    assert_eq!(cfg.rrf_k, 60.0);
    assert_eq!(cfg.no_hit_mode, NoHitMode::Strict);
    let merged = cfg.overlay(&serde_json::json!({"top_k": 3, "rerank_enabled": true}));
    assert_eq!(merged.top_k, 3);
    assert!(merged.rerank_enabled);
    assert_eq!(merged.max_context_tokens, 6000);
    assert_eq!(RetrievalConfig::from_json_or_default("").top_k, 6);
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_core --test sparse_fusion`
Expected: FAIL。

- [ ] **Step 3: 实现三个模块**

- `sparse_encode`：`jieba-rs` 分词（Jieba 实例较重，用 `OnceLock<Mutex<Jieba>>` 全局复用；按 crate 当前 API 迭代词）；词转小写、去掉纯空白/纯标点；对每个词 `idx = (xxh3_64(term.as_bytes()) as u32) & 0x7FFF_FFFF`；累计 tf；`value = 1.0 + (tf as f32).ln()`；按 idx 聚合并升序排序。
- `rrf_merge`：按上公式，`weights.len()` 不足时按 1.0；`lists[i]` 内按给定顺序取 rank。
- `retrieval.rs`：serde 默认值函数；`overlay` 用把 `self` 转 `serde_json::Value` → 对象逐 key 覆盖 → `serde_json::from_value`。

- [ ] **Step 4: 跑测试确认通过 + 回接 M1-5 设置校验**

Run: `cargo test -p ai_core --test sparse_fusion`
然后把 M1-5 `PUT /orgs/{id}/settings` 对 `default_retrieval_config` 的校验改为 `ai_core::RetrievalConfig` 解析后序列化存回（新值覆盖默认值），补一条非法字段类型 → 400 的断言；跑 `cargo test -p bee_admin --test platform_org_test`。Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_core admin/src/api/v1/app/orgs.rs admin/tests/platform_org_test.rs
git commit -m "feat(ai_core): add sparse encoder, rrf fusion and retrieval config"
```

---

### Task M2-6: `ai_index` 对象存储与 Qdrant REST 客户端

**Files:**
- Create: `crates/ai_index/src/storage.rs`、`crates/ai_index/src/qdrant.rs`、`crates/ai_index/src/error.rs`
- Modify: `crates/ai_index/src/lib.rs`
- Create: `crates/ai_index/tests/storage_test.rs`、`crates/ai_index/tests/qdrant_test.rs`

**Interfaces:**
- Consumes: `ai_core::sparse::SparseVector`。
- Produces（[development-plan.md](development-plan.md) §3.4 的落地签名）：
  - `storage::{ObjectStore, LocalStore}`：`async fn put(&self, key: &str, bytes: &[u8]) -> Result<(), IndexError>`、`async fn get(&self, key: &str) -> Result<Vec<u8>, IndexError>`、`async fn delete(&self, key: &str) -> Result<(), IndexError>`、`async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectMeta>, IndexError>`（`ObjectMeta { key: String, size: u64, last_modified: std::time::SystemTime }`；LocalStore 遍历前缀目录取文件元数据，S3Store（M4-4）用 ListObjectsV2；供 M2-12 孤儿对象清扫，第十四轮复核）；`LocalStore::new(root: impl Into<PathBuf>) -> Result<Self, IndexError>`（建目录；拒绝含 `..` 或绝对路径的 key）。
  - `qdrant::{QdrantIndex, Point, SearchFilter, QdrantHit}`：
    - `QdrantIndex::new(base_url: impl Into<String>) -> Self`（内部 `reqwest::Client`）
    - `async fn ensure_collection(&self, model_id: i64, dim: usize) -> Result<(), IndexError>`（collection `emb_{model_id}`；`{"vectors":{"dense":{"size":dim,"distance":"Cosine"}},"sparse_vectors":{"sparse":{}}}`；已存在且维度一致返回 Ok，维度不同 → `DimensionMismatch`；创建后（或已存在时幂等补建）为 `org_id / kb_id / doc_id / chunk_id`（integer）与 `enabled`（bool）建 payload 索引：`PUT /collections/{name}/index?wait=true`，body `{"field_name":"org_id","field_schema":"integer"}` 等）
    - `async fn upsert(&self, model_id: i64, points: &[Point]) -> Result<(), IndexError>`，`Point { pub id: i64, pub dense: Vec<f32>, pub sparse: SparseVector, pub payload: serde_json::Value }`
    - `async fn delete_points(&self, model_id: i64, filter: &SearchFilter) -> Result<(), IndexError>`（按 filter 删点，用于删文档/删 KB/重建索引）
    - `async fn set_chunk_enabled(&self, model_id: i64, chunk_id: i64, enabled: bool) -> Result<(), IndexError>`
    - `async fn search_dense(&self, model_id: i64, vector: &[f32], filter: &SearchFilter, limit: usize) -> Result<Vec<QdrantHit>, IndexError>`
    - `async fn search_sparse(&self, model_id: i64, vector: &SparseVector, filter: &SearchFilter, limit: usize) -> Result<Vec<QdrantHit>, IndexError>`
    - `SearchFilter { pub org_id: i64, pub kb_ids: Vec<i64>, pub doc_id: Option<i64>, pub chunk_id: Option<i64>, pub enabled_only: bool }`；`QdrantHit { pub chunk_id: i64, pub score: f32 }`（从 point id 取）。
    - `IndexError { Http(String), Status(u16, String), DimensionMismatch(String), Io(String) }`。

- [ ] **Step 1: 写失败的存储测试 `storage_test.rs`**

```rust
use ai_index::storage::{LocalStore, ObjectStore};
use std::sync::Arc;

#[tokio::test]
async fn local_store_roundtrip_and_traversal_guard() {
    let dir = tempfile::tempdir().unwrap();
    let s = LocalStore::new(dir.path()).unwrap();
    s.put("parsed/1/abc.md", b"hello").await.unwrap();
    assert_eq!(s.get("parsed/1/abc.md").await.unwrap(), b"hello");
    assert!(s.put("../escape", b"x").await.is_err());
    let metas = s.list_prefix("parsed/").await.unwrap();
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].key, "parsed/1/abc.md");
    s.delete("parsed/1/abc.md").await.unwrap();
    assert!(s.get("parsed/1/abc.md").await.is_err());
    let _obj: Arc<dyn ObjectStore> = Arc::new(s);
}
```

Qdrant 测试 `qdrant_test.rs`（守卫：`AK_TEST_QDRANT_URL` 未设置则 return）：model_id = `9_000_000_000_000_009_001`，dim=4：`ensure_collection` 两次幂等；`GET /collections/{name}` 的 `payload_schema` 含 `org_id / kb_id / doc_id / chunk_id / enabled`（payload 索引已建）；`upsert` 两个点（一个 enabled payload）；`search_dense` 与 `search_sparse` 命中；`set_chunk_enabled(false)` 后 `enabled_only=true` 检索不到；`delete_points(doc filter)` 后为空；维度不符返回 `DimensionMismatch`；测试末尾 DELETE collection 清理。

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_index --test storage_test`（Qdrant 测试：`AK_TEST_QDRANT_URL=http://127.0.0.1:6333 cargo test -p ai_index --test qdrant_test`）
Expected: 编译失败。

- [ ] **Step 3: 实现 `storage.rs`、`qdrant.rs` 与 `error.rs`**

- Qdrant 地址：`{base}/collections/{name}/points/...`、`/points/search`、`/points/delete?wait=true`、`/points/payload?wait=true`、`/index?wait=true`；filter JSON：must = `[{key:"org_id",match:{value}}, {key:"kb_id",match:{any:[...]}}, ...enabled/{key:"enabled",match:{value:true}}]`；search body：`{"vector":{"name":"dense","vector":[...]},"filter":...,"limit":...,"with_payload":false}`；sparse：`{"name":"sparse","vector":{"indices":[...],"values":[...]}}`。
- payload 索引创建：`GET /collections/{name}` 读现有 `payload_schema`，缺哪个字段就 `PUT /collections/{name}/index?wait=true` 补建（已存在的索引重复创建返回 200 / 已存在即可忽略）。
- 所有 HTTP 非 2xx → `IndexError::Status(code, body 前 300 字符)`。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_index --test storage_test && AK_TEST_QDRANT_URL=http://127.0.0.1:6333 cargo test -p ai_index --test qdrant_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_index
git commit -m "feat(ai_index): add object storage and qdrant rest adapter"
```

---

### Task M2-7: `ai_llm` Embedding 调用（OpenAI 兼容，批量）

**Files:**
- Create: `crates/ai_llm/src/{types.rs,error.rs,openai.rs,gateway.rs}`
- Modify: `crates/ai_llm/src/lib.rs`
- Create: `crates/ai_llm/tests/embed_test.rs`
- Modify: `crates/ai_llm/Cargo.toml`（dev: `axum = "0.8"`）

**Interfaces:**
- Consumes: —
- Produces:
  - `types::{ProviderKind, ProviderConfig, TokenUsage, ChatMessage, ChatRole, ChatParams, ChatDelta, ModelKind}`（与 [development-plan.md](development-plan.md) §3.4 一致；`ProviderKind` serde `snake_case`：`openai_compatible` / `anthropic` / `ollama`；`ModelKind`：`chat` / `embedding` / `rerank`）。
  - `error::LlmError { Upstream(String), Timeout, RateLimited, Config(String) }`。
  - `gateway::Gateway::new(client: reqwest::Client) -> Self`；`async fn embed(&self, provider: &ProviderConfig, model: &str, inputs: &[String]) -> Result<Vec<Vec<f32>>, LlmError>`：`base_url` 去尾斜杠 + `/embeddings`；每批最多 32 条（`EMBED_BATCH_SIZE`）循环请求；`Authorization: Bearer {api_key}`（api_key 为空时不带）；按响应 `data[].index` 排序对齐；`Ollama` 与 `OpenAiCompatible` 走同一适配（`base_url` 含 `/v1`）。超时 60s → `Timeout`；非 2xx → `Upstream`；JSON 解析失败 → `Upstream`。

- [ ] **Step 1: 写失败测试 `embed_test.rs`（本地 axum mock）**

用 `axum` 起随机端口 mock `/embeddings`：读请求体 `input` 数组，返回 `{"data":[{"index":i,"embedding":[i as f32, 1.0]} ...]}`，并用 `AtomicUsize` 记录请求次数。断言：
1. 输入 2 条 → 返回 2 个向量且按 index 对齐（即使 mock 故意倒序返回）。
2. 输入 33 条 → mock 收到 2 次请求（32 + 1），总向量 33 个。
3. mock 返回 500 → `Err(LlmError::Upstream(_))`。
4. 请求头带 `authorization: Bearer test-key` 且 body 的 `model == "emb-model"`（mock 用 `HeaderMap` 断言）。

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_llm --test embed_test`
Expected: 编译失败。

- [ ] **Step 3: 实现类型、错误与嵌入调用**

请求体 `{"model": model, "input": batch}`；响应结构 `{data:[{index, embedding: [f32]}]}`；对每批校正长度并拼接。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_llm --test embed_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_llm
git commit -m "feat(ai_llm): add openai-compatible embedding gateway"
```

---

### Task M2-8: 知识数据模型与表（`ai_store`：KB / 文档 / 分块 / 解析缓存 + LLM 供应商 / 模型）

**Files:**
- Create: `crates/ai_store/src/models/knowledge_base.rs`、`kb_document.rs`、`kb_chunk.rs`、`parse_cache.rs`、`llm_provider.rs`、`llm_model.rs`、`usage_daily.rs`、`usage_log.rs`、`crates/ai_store/src/usage.rs`（第十四轮复核：usage 表与 `record_usage` 共享事务 helper 前移到本任务，M2-12 worker 嵌入记账与 M3-6 admin 记账共用）
- Modify: `crates/ai_store/src/models/mod.rs`、`crates/ai_store/src/schema.rs`
- Modify: `admin/tests/common/mod.rs`（`reset_db` 追加 `knowledge_base, kb_document, kb_chunk, parse_cache, llm_provider, llm_model, usage_daily, usage_log`）
- Modify: `admin/tests/platform_schema_test.rs`（追加表与唯一键断言）

**Interfaces:**
- Consumes: `ai_store` 既有模型模式（M1-3）。
- Produces: 模型与表（i64 雪花主键；时间 `NaiveDateTime`，`JSON` 字段用 `String` 存）：
  - `KnowledgeBase`（表 `knowledge_base`）：`id, org_id, name, description, embedding_model_id: i64, chunk_config: String, status: i8(1/0), created_by: i64, created_at, updated_at`。
  - `KbDocument`（表 `kb_document`）：`id, org_id, kb_id, title, source_type: String(file/url/qa/note), source_key: String, source_uri: String, content_md5: String, mime: String, size: i64, status: i8(0 pending/1 parsing/2 indexing/3 ready/4 failed), error: String, chunk_count: i32, token_count: i32, version: i64, created_by: i64, created_at, updated_at`。
  - `KbChunk`（表 `kb_chunk`）：`id, org_id, kb_id, doc_id, ordinal: i32, content: String, token_count: i32, heading_path: String, enabled: i8(1/0), content_hash: String, created_at, updated_at`。
  - `ParseCache`（表 `parse_cache`）：`id, org_id, content_md5, parsed_object_key, status: i8(0 pending/1 ready/2 failed), parser_version: i32, error: String, created_at, updated_at`，唯一键 `(org_id, content_md5)`。
  - `LlmProvider`（表 `llm_provider`）：`id, name, kind: String(openai_compatible/anthropic/ollama), base_url, api_key_enc: String, enabled: i8, config: String(JSON), created_at, updated_at`。
  - `LlmModel`（表 `llm_model`）：`id, provider_id, model_name, kind: String(chat/embedding/rerank), dimension: i32, context_length: i32, max_output: i32, is_default: i8, enabled: i8, created_at, updated_at`。
  - `UsageDaily`（表 `usage_daily`）：`id, org_id, stat_date: String("YYYY-MM-DD"), model_id: i64, kind: String, requests: i64, prompt_tokens: i64, completion_tokens: i64`，唯一键 `(org_id, stat_date, model_id, kind)`；`UsageLog`（表 `usage_log`）：`id, org_id, user_id, model_id, kind, prompt_tokens, completion_tokens, ref_id: i64, created_at`，索引 `(org_id, created_at)`；`ai_store::usage::record_usage(pool, org_id, user_id, model_id, kind, prompt_tokens: i64, completion_tokens: i64, ref_id) -> Result<(), String>`：**同一 DB 事务内**插 `usage_log` + upsert `usage_daily`（`INSERT … ON DUPLICATE KEY UPDATE requests=requests+1, prompt_tokens=prompt_tokens+VALUES(prompt_tokens), …`），任一失败整体回滚；admin `llm_gate` 与 M2-12 worker 共用（参数用原始整数，避免 `ai_store` 依赖 `ai_llm`）。
  - 索引：`idx_kb_org (org_id)`、`idx_kb_doc_kb (kb_id, status)`、`idx_kb_doc_hash (kb_id, content_md5)`、`idx_chunk_doc (doc_id, ordinal)`、`idx_chunk_org_kb (org_id, kb_id)`、`idx_llm_model_provider (provider_id)`、`idx_llm_model_kind (kind, enabled)`、`idx_usage_log_org (org_id, created_at)`。

- [ ] **Step 1: 扩展 `platform_schema_test.rs`**

追加断言：八张表存在（含 `usage_daily` / `usage_log`）；`parse_cache` 唯一键 `(org_id, content_md5)` 重复插入报 1062；`usage_daily` 唯一键 `(org_id, stat_date, model_id, kind)` 重复插入报 1062；`kb_chunk` 按 `doc_id` 可查询（索引存在：`information_schema.statistics` 查到 `idx_chunk_doc`）；`ai_store::usage::record_usage` 事务性（`usage_daily` 写入失败时 `usage_log` 不残留）。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_schema_test`
Expected: FAIL。

- [ ] **Step 3: 实现模型与 DDL**

字段类型：雪花 id 用 `BIGINT`；`status/enabled/is_default/kind` 用 `TINYINT`；长文本 `content/error/description` 用 `TEXT`；`payload/chunk_config/config/default_retrieval_config` 用 `JSON` 或 `TEXT`（按 bee_orm 对 String 字段映射；若 bee_orm 模型字段是 String，就用 `TEXT`/`VARCHAR(4096)` 保证可读写）。DDL 进 `ai_store::schema::statements()`，由 admin 启动建表流程执行。

- [ ] **Step 4: 跑测试确认通过**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_schema_test && cargo check --workspace`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_store admin/tests
git commit -m "feat(ai_store): add kb, document, chunk, parse-cache and llm models"
```

---

### Task M2-9: Redis Streams 队列、`ai_worker` 配置与 `kb_job`

**Files:**
- Create: `crates/ai_store/src/models/kb_job.rs`（表 `kb_job`：`id, org_id, kind: String, ref_id: i64, status: i8(0 queued/1 running/2 done/3 failed), attempts: i32, error: String, payload: String, idempotency_key: String, next_attempt_at: Option<NaiveDateTime>, stream_entry_id: Option<String>, created_at, updated_at`；索引 `idx_job_status (status)`、`idx_job_kind_ref (kind, ref_id)`；`stream_entry_id` 为第十四轮复核：XADD 成功后回写的 Redis entry id，用于 queued 补偿扫描）
- Modify: `crates/ai_store/src/models/mod.rs`、`crates/ai_store/src/schema.rs`
- Create: `crates/ai_worker/src/queue.rs`、`crates/ai_worker/src/conf.rs`
- Modify: `crates/ai_worker/src/lib.rs`、`crates/ai_worker/Cargo.toml`（加 `redis = { version = "0.27", features = ["tokio-comp", "streams"] }`、`tracing-subscriber`）
- Create: `admin/src/job_queue.rs`
- Modify: `admin/Cargo.toml`（加 `redis`、`ai_worker = { path = "../crates/ai_worker" }`）
- Modify: `admin/src/main.rs`（注册 `kb_requeue_stuck` 定时任务 + 启动时执行一次）
- Modify: `admin/tests/common/mod.rs`（`reset_db` 追加 `kb_job`）
- Create: `crates/ai_worker/tests/queue_test.rs`、`crates/ai_worker/tests/conf_test.rs`、`admin/tests/platform_job_queue_test.rs`

**Interfaces:**
- Consumes: `ai_store::models::KbJob`；admin 的 `AppState::redis()`、`state.next_id()`。
- Produces:
  - **队列裁剪（第十三轮复核）**：定期仅对早于安全窗口（≥ `reclaim_idle_ms` + 最大重试退避 + 余量，默认 24h）且不在 PEL / 未被重试引用的条目执行 `XTRIM {stream} MINID ~ <cutoff>`，同样裁剪死信流；`XINFO STREAM` / `XLEN` 指标与长度告警；测试：ACK 后旧消息被裁剪、仍 pending / 待重试消息不被裁。
  - `ai_worker::queue::{JobKind, Job, job_to_json, job_from_json, enqueue, QueueConsumer, RetryOutcome, QueueError}`：签名见 [development-plan.md](development-plan.md) §3.4；`JobKind` serde `snake_case`（`ingest/reindex/chunk_reembed/summarize`）；`enqueue(conn, stream, job) -> Result<String, QueueError>`（返回 XADD 的 entry id）；`QueueConsumer::new(conn, stream, group, consumer_name)` 创建消费组（忽略 BUSYGROUP）；`read_next(block_ms) -> Result<Option<(String, Job)>, QueueError>`（`XREADGROUP GROUP … COUNT 1 BLOCK block_ms STREAMS stream ">"`）；`ack(entry_id)`；`retry_or_dead(entry_id, job, max_retries, error) -> Result<RetryOutcome, QueueError>`（`RetryOutcome { Retried, Dead }`：`attempts+1 <= max_retries` → XACK + XADD 原 stream（新 attempts）；否则 XACK + XADD `{stream}:dead`）；`reclaim_stale(&mut self, min_idle_ms: u64) -> Result<Vec<(String, Job)>, QueueError>`（用 `XAUTOCLAIM {stream} {group} {consumer} {min_idle_ms} 0-0 COUNT 10` 或 `XPENDING` + `XCLAIM` 把 idle 超阈值的 pending 消息收归本消费者，返回其 entry_id 与解析后的 Job）。
  - `ai_worker::conf::WorkerConf { db_dsn, redis_url, redis_key_prefix, qdrant_url, storage_driver, storage_dir, stream, group, max_retries, snowflake_worker, snowflake_dc, encrypt_key }`；`WorkerConf::from_ini(text: &str) -> Result<WorkerConf, String>`（读 `[db] dsn`、`[redis] url/key_prefix`、`[qdrant] url`、`[storage] driver/dir`、`[queue] stream/group/max_retries`、`[app] snowflake_worker/snowflake_dc/encrypt_key`）。
  - `admin::job_queue::enqueue_job(state: &AppState, kind: JobKind, org_id: i64, ref_id: i64, payload: serde_json::Value, idempotency_key: String) -> Result<i64, ApiError>`：插 `kb_job(status=0)` → XADD `Job{id, …}` → 回写 `kb_job.stream_entry_id`；XADD 失败 → 把该 `kb_job` 置 `status=3, error=…` 并返回 500（调用方负责把刚创建的业务对象置失败，如文档 `status=4` / `summary_task` failed，用户可重试）。
  - **queued 补偿扫描（第十四轮复核：DB 写入与 XADD 之间崩溃的补偿）**：`admin::job_queue::requeue_stuck_queued(state: &AppState, older_than_secs: i64, limit: usize) -> Result<usize, ApiError>`：查 `kb_job WHERE status=0 AND stream_entry_id IS NULL AND next_attempt_at IS NULL AND updated_at < NOW() - INTERVAL ? SECOND ORDER BY id LIMIT ?`（默认 older_than_secs=120、limit=100）→ 逐条 `XADD` 同 `Job`（payload / idempotency_key 原样）→ 成功后 `UPDATE kb_job SET stream_entry_id=?, updated_at=NOW() WHERE id=? AND status=0`；XADD 失败仅记 warn 跳过（下轮重试）；重复投递由 worker 幂等处理（文档锁 + 版本守卫 + 重投递幂等测试）。注册为 admin 定时任务 `kb_requeue_stuck`（每 60 秒）并在 admin 启动时执行一次。

- [ ] **Step 1: 写失败测试**

`crates/ai_worker/tests/queue_test.rs`（守卫：`AK_TEST_REDIS_URL` 未设置则 return；stream 名带 `ak_test:` + 随机后缀，清理时 DEL）：
1. `enqueue` 后 `read_next(100)` 拿到同 id/kind/payload 的 Job；
2. `ack` 后该消息不再被 `read_next` 读到；
3. `retry_or_dead`：`attempts=0, max_retries=2` → 第一次 `Retried` 且新消息 `attempts=1`；第二次 `Retried`（attempts=2）；第三次 `Dead`，且 `{stream}:dead` 里有该消息；
4. `reclaim_stale`：消费者 A `read_next` 拿到消息但不 ack（模拟崩溃）→ 消费者 B `reclaim_stale(0)`（测试用 0ms 阈值）能拿回同一 entry_id 与 Job，随后 `ack` 后不再出现。
5. 重试退避（第七轮复核）：`retry_backoff_secs = 5,30,120` 时第一次 `Retry` 后 `kb_job.next_attempt_at` ≈ now+5s 且不立即重新入队；把 `next_attempt_at` 改到过去后到期扫描 `enqueue_due_delayed` 才重新 `XADD`；重试耗尽进入 `{stream}:dead`。

`crates/ai_worker/tests/conf_test.rs`：内联 INI 文本包含 M1-2 测试配置的完整段落 → 断言字段值（如 `max_retries == 3`、`snowflake_worker == 1`、`encrypt_key` 非空）；缺 `[db] dsn` → `Err`。

`admin/tests/platform_job_queue_test.rs`（守卫：DSN + `AK_TEST_REDIS_URL` + 本地启动 server）：
1. **queued 补偿**：直接插 `kb_job(status=0, stream_entry_id=NULL, next_attempt_at=NULL, updated_at=NOW()-3 MINUTE, payload=…)` → 调 `requeue_stuck_queued(&state, 120, 100)` 返回 1；`XREADGROUP` 能读到同一 Job；该行 `stream_entry_id` 非空且 `updated_at` 已刷新；再调一次返回 0（不重复入队）。
2. **未超时不扫**：刚插入的 `status=0, stream_entry_id=NULL`（`updated_at=NOW()`）不被扫；`stream_entry_id` 非空的行不被扫（等待中 / 延迟重试中）；`next_attempt_at` 非空的行不被扫。
3. **正常入队回写**：`enqueue_job` 成功后该 `kb_job.stream_entry_id` 非空且等于 stream 中消息 entry id。
4. **XADD 失败**：mock / 停掉 Redis 连接模拟 `enqueue_job` 失败 → 该 `kb_job` 为 `status=3` 且 `error` 非空、接口返回 500，调用方业务对象为 failed。

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_worker --test conf_test`；`AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p ai_worker --test queue_test`；`BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_job_queue_test`
Expected: 编译失败。

- [ ] **Step 3: 实现 `queue.rs`、`conf.rs`、`job_queue.rs` 与 `kb_job`**

- 队列错误统一 `QueueError { Redis(String), Json(String) }`；`read_next` 把空结果（超时）映射为 `Ok(None)`；解析 Redis 嵌套数组时兼容单/多消息形态。
- `admin/src/main.rs` 增加 `mod job_queue;`；在 admin 既有定时任务注册表注册 `kb_requeue_stuck`（每 60 秒执行 `requeue_stuck_queued(&state, 120, 100)`，M4-9 后续加分布式锁）并在启动完成后异步执行一次。
- `kb_job` 模型与 DDL 按 Files 中字段；增 `(org_id, status)` 索引（供 V11-M-16 在途计数）。
- 租约回收语义（第六轮复核）：`reclaim_stale(min_idle_ms)` 只回收心跳过期的消息——生产阈值 15 分钟（`[queue] reclaim_idle_ms` 默认 900000，必须大于心跳间隔 `heartbeat_secs` 默认 60）；`kb_job.updated_at` 作为任务心跳（M2-12 每 60s 刷新）；`ack` 约定：持锁者正常 / 重试 / 死信路径照常 ACK，**拿不到锁的重复投递不 ACK**（保留 pending，仅当 `kb_job.status=2` 已完成时 ACK）。
- 失败重试退避（第七轮复核）：`[queue] retry_backoff_secs`（默认 `5,30,120` 秒，超出取最后一项）；`RetryOutcome` 增 `Delayed { next_attempt_at }`——`retry_or_dead` 在未耗尽时不再立即 `XADD`，而是写 `kb_job.next_attempt_at = NOW() + delay` 并 `XACK`；`enqueue_due_delayed(state, now)` 由 worker 空闲循环（每 5s）把 `status=0 AND next_attempt_at <= NOW()` 的到期任务重新 `XADD`，**XADD 成功后再更新 `stream_entry_id` 并重置 `next_attempt_at`**（第十四轮复核；撤销/失败顺序保证崩溃后要么下轮重投、要么不丢）；`reclaim_stale` / 处理循环跳过未到期任务；耗尽后写死信。
- queued 补偿（第十四轮复核）：`kb_job.stream_entry_id` 在 `enqueue_job` / `enqueue_due_delayed` / `requeue_stuck_queued` XADD 成功后回写；`requeue_stuck_queued` 兜住「插 `kb_job(status=0)` 后、XADD 前进程崩溃」的窗口（仅扫 `stream_entry_id IS NULL` 的 queued 行，避免误扫仍在 stream 排队的任务）；XADD 失败时 `enqueue_job` 置 failed + 调用方业务对象置 failed。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_worker --test conf_test && AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p ai_worker --test queue_test && BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_job_queue_test && cargo check -p bee_admin`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_store crates/ai_worker admin/Cargo.toml admin/src admin/tests/common/mod.rs
git commit -m "feat: add redis streams job queue and kb_job tracking"
```

---

### Task M2-10: 知识库管理、文档记录与 QA / 笔记提交 API

**Files:**
- Create: `admin/src/api/v1/app/kbs.rs`、`admin/src/api/v1/app/documents.rs`、`admin/src/api/v1/app/models.rs`
- Modify: `admin/src/api/v1/app/mod.rs`、`admin/src/main.rs`（挂 `/api/v1/app/kbs`、`/api/v1/app/documents`、`/api/v1/app/models`）
- Modify: `admin/Cargo.toml`（加 `ai_core`、`ai_index`、`ai_llm`、`ai_store` 已加，`md-5 = "0.10"`）
- Create: `admin/tests/platform_kb_test.rs`

**Interfaces:**
- Consumes: `require_member/require_admin`、`ai_worker::queue::{JobKind, Job}` + `job_queue::enqueue_job`（M2-9）、`ai_store::models::{KnowledgeBase, KbDocument, KbChunk, LlmModel}`、`ai_core::chunk::ChunkConfig`、`hid`。
- Produces: 路由按 [development-plan.md](development-plan.md) §3.1 的 `kbs` 与 `documents`（除 `file` 上传登记与 `url` 抓取，M2-11 实现 `source_type=file|url` 的提交分支；本任务实现 `qa` / `note` 与列表/详情/删除/retry/reindex）。
  - `GET /api/v1/app/models?org_id=`：`require_member`；返回 `enabled=1` 的模型 `[{id, model_name, kind, dimension, is_default}]`（id 为 hashid；供 Flutter 建库选择 embedding 模型与组织设置选择 chat 模型）。
  - `KB` 写操作（创建/改名/配置变更/删除/reindex）要求 `require_admin`；读与提交文档要求 `require_member`。
  - 创建 KB：`embedding_model_id` 必须存在、`kind == "embedding"`、`enabled == 1`，否则 400 `kb.embedding_model_invalid`；`chunk_config` 缺省用 `[rag]` 默认值；`chunk_config` 经 `ChunkConfig::validate()` 校验（`min_tokens <= target_tokens <= max_tokens`、`overlap_tokens < target_tokens`、各值 > 0、`strategy` 仅 `structural`/`qa`），非法返回 400 `kb.invalid_chunk_config`（创建与配置变更同样校验，且不落库）。
  - `PUT /api/v1/app/kbs/{kb_id}/config {embedding_model_id?, chunk_config?, confirm_reindex?}`（admin）：校验新 `embedding_model_id`（同上规则）与 `chunk_config`；**任一字段与现值不同** → 若换了嵌入模型，先 `QdrantIndex::delete_points(old_model_id, filter{org_id, kb_ids:[kb_id]})` 清掉旧 collection 里该 KB 的点；更新 `knowledge_base` 行；对该 KB 所有 `status=3(ready)` 文档 `version += 1, status = 0, error = ""` 并逐条入队 `Reindex`（幂等键 `doc:{id}:v{version}`）。**配置变更确认（第十五轮复核：防呆）**：若会产生有效变化且将触发重建，而请求体未带 `confirm_reindex: true` → 不改任何数据，返回 409 `kb.reindex_confirm_required`，`data: {ready_docs, total_chunks, embedding_model_changed, chunk_config_changed}`；带 `confirm_reindex: true` 才执行上述变更。无变化 → 200 且不触发重建。
  - `DELETE /api/v1/app/kbs/{kb_id}`（admin，第十五轮复核：防呆）：请求体必须为 `{"confirm_name": "<KB 名称>"}` 且与 `knowledge_base.name` 完全一致，否则 400 `kb.confirm_mismatch` 且不删除；通过后按现有逻辑清分块 / 向量 / 对象存储（v1.1 V11-C-08 升级为软删 + delete-preview）。
  - `POST /api/v1/app/kbs/{kb_id}/reindex`（admin）：对全部 `ready` 文档执行同样的版本 +1、置 pending 并入队 `Reindex`；返回 `{queued: N}`。
  - 提交 QA：`title = question`（截断 128 字符）；把 `{"question":…,"answer":…}` 写到对象存储 `raw/{org_id}/{md5}.json`；`content_md5 = md5(question + "\n" + answer)`；`source_key` 指向该对象；插 `kb_document(status=0)` → `enqueue_job(Ingest, org_id, doc_id, payload={"doc_id":doc_id}, idempotency_key="doc:{doc_id}:v1")`。**中断补偿（第十四轮复核）**：对象写入后若 DB 插入或入队失败 → 仅当同 org 无其他 `kb_document` 引用该 `source_key` 时尽力删除该对象（失败只记 warn，由 M2-12 孤儿清扫兜底）；`enqueue_job` 失败 → 把该文档置 `status=4, error="任务入队失败"` 并返回 500（可 retry）。
  - 提交笔记：同上，`raw/{org_id}/{md5}.txt` 存正文，`source_type=note`（同上补偿）。
  - 删除文档（`DELETE /api/v1/app/documents/{doc_id}`）：要求 admin 角色；删 `kb_chunk` 行；调 `QdrantIndex::delete_points(embedding_model_id, filter{org_id, kb_ids:[kb_id], doc_id:Some(doc)})`；删 `kb_document`；若同 org 无其他文档引用该 `content_md5` → 删 `parse_cache` 行、对象存储原件与解析产物；**删除被删分块对应的 Redis embedding 缓存 `{prefix}emb:{model_id}:{content_hash}`（第八轮复核；KB 删除与回收站 purge 同样处理）**。Qdrant 不可用时返回 500 且不删库行（先删向量后删库）。 **删除与在途任务竞态（第五轮复核）**：删除文档 / 删除 KB 不需要抢 `lock:doc:{id}`，直接删行即可让在途 worker 的版本守卫失败（M2-12 在阶段 1 / 5 / 9 / 10 前校验文档存在且 `version` 未变，失败则放弃并不写数据）；删除后不得遗留 worker 写回的 `kb_chunk` 与 Qdrant 点（由 M2-12 清理本次插入的 chunk 与点）。
  - `retry`：仅 `status == failed(4)` 允许，置 `status=0, error=""`，清 `kb_job` 旧失败记录后重新入队（同 version，`idempotency_key` 保持一致）；`reindex`：`version += 1`、`status=0`，入队 `Reindex`。

- [ ] **Step 1: 写失败的集成测试 `platform_kb_test.rs`**

前置：需要库 + Redis（`AK_TEST_REDIS_URL` 未设置时 `return`）；用 sqlx 直接插一条 `llm_provider` 与 `llm_model(kind='embedding', dimension=4, enabled=1)`（id 用 `common::new_row_id()`，provider 的 `api_key_enc` 用 admin 加密格式？——测试里该模型只用于建库校验，不触发调用；api_key_enc 填空串即可）。断言：
1. A 注册 → 创建 KB（org=个人组织, embedding_model_id=hashid, name="默认库"）→ 200；`GET /api/v1/app/kbs?org_id=…` 含 1 条。
2. 非法嵌入模型（chat 模型 id 或不存在 id）→ 400 `kb.embedding_model_invalid`。
3. B（非成员）访问 KB 详情 / 提交文档 → 404；B 访问 A 的 KB 列表（org_id=A 的 org）→ 404。
4. 成员（A 邀请 B 为 member 后）能提交 QA 与 note，不能创建 KB（403 `org.role_denied`）。
5. 提交 note → 返回 doc id；`GET /documents/{id}` 状态 pending；Redis `XLEN kb:jobs` 至少增加 1；`kb_job` 表有对应行（status=0, kind='ingest', ref_id=doc id）。
6. 同 KB 同内容 note 重复提交 → 409 `kb.duplicate_document`（比较 `(kb_id, content_md5)`）。
7. `retry` 对非 failed 文档 → 400；`reindex` 后文档 `version` 加 1、状态 pending，并多一条 kb_job。
8. **配置变更触发全库重建**：造一条 `status=3` 的文档；`PUT /kbs/{kb}/config {"chunk_config":{"target_tokens":300}, "confirm_reindex": true}` → 文档变 `status=0`、`version` +1、新增 `reindex` 的 `kb_job`；`POST /kbs/{kb}/reindex` 再各 +1 并返回 `{queued:1}`；不带变化字段的 PUT 不产生新任务；非法 `embedding_model_id` → 400；换成一个启用的 embedding 模型（需带 `confirm_reindex: true`；Qdrant 测试环境可用时顺带断言旧 collection 该 KB 点被清空）→ `knowledge_base.embedding_model_id` 更新。
9. 非法 hashid → 400。
9b. **删除清缓存（第八轮复核）**：入库完成后把该文档分块的 `emb:{model_id}:{content_hash}` 写入 Redis → 删除文档 → 断言这些键被删除（或不存在）。
9c. **配置变更确认与配置校验（第十五轮复核：防呆）**：`PUT /kbs/{kb}/config {"embedding_model_id": new_id}` 不带 `confirm_reindex` → 409 `kb.reindex_confirm_required`，`data.ready_docs/total_chunks/embedding_model_changed` 正确且 KB / 文档 / 队列未变；带 `confirm_reindex: true` 才生效；非法 `chunk_config`（overlap ≥ target、min > max、空名称）→ 400 `kb.invalid_chunk_config` 且不落库。
9d. **删库确认（第十五轮复核：防呆）**：`DELETE /kbs/{kb}` 缺少或错误的 `confirm_name` → 400 `kb.confirm_mismatch` 且 KB / 分块仍在；正确名称 → 删除成功。
9e. **提交中断补偿（第十四轮复核）**：模拟入队失败（如 Redis 不可用）提交 note / QA → 接口 500，文档 `status=4`、`error` 非空；可对 failed 文档 retry 后恢复；对象存储中该 `source_key` 若仍存在则必须仍有 `kb_document` 引用（无残留孤儿对象）。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_kb_test`
Expected: FAIL。

- [ ] **Step 3: 实现 `kbs.rs` 与 `documents.rs`**

- 按 Interfaces 实现；`admin/src/api/v1/app/mod.rs` 暴露 `pub mod auth; pub mod orgs; pub mod kbs; pub mod documents; pub mod models;`。
- `md-5` 用来算 `content_md5`（hex 小写）。
- `chunk_config` 存 JSON 字符串（`ai_core::chunk::ChunkConfig` 序列化）；创建与 `PUT config` 先调用 `ChunkConfig::validate()`，失败返回 400 `kb.invalid_chunk_config`；`PUT config` 在确认缺失时先计算影响（`ready` 文档数、分块总数）返回 409 `kb.reindex_confirm_required`，不得提前删除向量或改行；`DELETE /kbs/{kb}` 校验 `confirm_name` 后再执行删除。
- 配置变更 / 重建索引的清理与入队顺序：先删旧向量（换模型时）→ 更新 KB 行 → 逐文档事务内 `version+1, status=0` 并写 `kb_job` → 循环结束后统一 `XADD`（失败文档保持 pending 且 `kb_job` 置 failed）。

- [ ] **Step 4: 跑测试确认通过**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_kb_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/Cargo.toml admin/src admin/tests/platform_kb_test.rs
git commit -m "feat: add KB management and qa/note document submission APIs"
```

---

### Task M2-11: 文件分片上传（aetherupload 文档接入）与 URL 提交（SSRF 防护）

**Files:**
- Create: `admin/src/api/v1/app/upload.rs`、`admin/src/url_fetch.rs`
- Modify: `admin/src/api/v1/app/documents.rs`（补 `source_type=file|url` 分支）、`admin/src/api/v1/app/mod.rs`、`admin/src/main.rs`
- Modify: `admin/src/state.rs`（`kb_aether: Arc<aetherupload::Runtime>`；按 `[storage] dir` 装配）
- Create: `admin/tests/platform_submit_test.rs`

**Interfaces:**
- Consumes: aetherupload-rust 内核与 `admin/src/api/v1/avatar.rs` 的接线方式（preprocess / chunk 两条路由 + 秒传 + 魔数校验）；`ai_core::parse::{parse_bytes, SourceKind, kind_from_filename}`；`ai_worker::queue`。
- Produces:
  - `POST /api/v1/app/kb-upload/preprocess`（`AppAuth`；表单含 `kb_id`、`filename`、`size`）：校验用户是 kb 所在 org 成员（否则 404）；校验扩展名白名单（PDF/DOCX/XLSX/PPTX/MD/MARKDOWN/TXT/HTML/HTM/CSV）与大小上限 50MB；返回 aetherupload 预上传响应（与 admin 头像上传同协议；含秒传命中形态）。`POST /api/v1/app/kb-upload/chunk` 分片追加。
  - `admin/src/url_fetch.rs`：`pub fn is_blocked_ip(ip: IpAddr) -> bool`（loopback / private / link-local / unique-local / unspecified / multicast / broadcast 均 true）；`pub struct FetchedPage { final_url, markdown, title }`；`pub enum UrlFetchError { Blocked(String), FetchFailed(String), TooLarge, UnsupportedType }`；`pub async fn fetch_page(url: &str, allow_loopback: bool) -> Result<FetchedPage, UrlFetchError>`：仅 http/https；域名解析后所有 IP 均须 `!is_blocked_ip`（`allow_loopback=true` 时放行 loopback，仅测试配置这样开）；`reqwest` 重定向策略 `none()`（3xx → `Blocked("不允许重定向")`）；超时 10s；响应体上限 2MB（逐块读取，超过 → `TooLarge`）；Content-Type 只接受 `text/html` / `application/xhtml+xml` / `text/plain` / `text/markdown`；用 `ai_core::parse::parse_bytes` 转 Markdown；标题取 `ParsedDoc.title`。
  - `POST /api/v1/app/kbs/{kb_id}/documents` 的 `source_type=file`：请求体 `{source_type:"file", upload:{resource_key, filename, mime, size}}`；校验 resource 存在（对象存储/上传目录）、服务端流式重算 MD5；同 KB 重复 → 409 `kb.duplicate_document`；插 `kb_document(source_type=file, source_key, title=filename, content_md5, mime, size, status=0)` → 入队 Ingest。**中断补偿（第十四轮复核）**：登记失败（重复校验 / DB / 入队）→ 仅当无任何 `kb_document` 引用同一 `source_key` 或 `content_md5` 时尽力删除已完成的上传资源（失败只记 warn，由 M2-12 孤儿清扫兜底）；`enqueue_job` 失败 → 文档置 `status=4, error="任务入队失败"` 返回 500（可 retry）。
  - `source_type=url`：`{url}` → `fetch_page(&url, cfg.rag().allow_loopback_fetch)`：`Blocked` → 400 `doc.url_blocked`、`FetchFailed` → 400 `doc.url_fetch_failed`、`TooLarge` → 400 `doc.unsupported_type`（超限）、`UnsupportedType` → 400 `doc.unsupported_type`；成功 → `content_md5 = md5(markdown)`、`parse_cache(org, md5, parsed_object_key=`parsed/{org}/{md5}.md`, status=1)` 写入且对象存储落 Markdown、插 `kb_document(source_type=url, source_uri=url, title=…, status=0)` → 入队 Ingest。**中断补偿**：插入 / 入队失败同 file 分支（无引用才删 `parsed/` 对象与 `parse_cache` 行）；入队失败文档 `status=4` 返回 500。

- [ ] **Step 1: 写失败的集成测试 `platform_submit_test.rs`**

测试（守卫：DSN + Redis + 本地可绑端口）：
1. **URL 成功**（测试配置 `allow_loopback_fetch = true`）：测试内用 axum 起 mock 页面 `GET /page` 返回 `<html><head><title>测试文章</title></head><body><article><p>文章正文内容。</p></article></body></html>`；提交 URL → 200 返回 doc id；`kb_document` `source_type=url`、`status=0`；`parse_cache` 有 `(org_id, md5)` ready 行；对象存储存在解析产物。
2. **重定向被拒**：mock 页面 `/redir` 返回 302 → 提交 → 400 `doc.url_blocked`。
3. **私网被拒**：`start_server_conf` 把 `allow_loopback_fetch` 改回 `false`（另起一个进程），提交 `http://127.0.0.1:…/page` → 400 `doc.url_blocked`。
4. **文件上传**：构造一个 `.md` 文件 bytes，按 aetherupload 协议调用 preprocess + 分片（参考 admin 头像测试 `api_avatar_test.rs` 的调用方式，但带 `kb_id`）；再调用 `POST /kbs/{kb}/documents {source_type:"file", upload:{…}}` → 200，`content_md5 == md5(bytes)`；同一 KB 再传同内容 → 409 `kb.duplicate_document`；非白名单扩展名（`.exe`）在 preprocess 被 400。
5. `is_blocked_ip` 单元测试（写在 `url_fetch.rs` 的 `#[cfg(test)]`）：`127.0.0.1 / 10.0.0.1 / 172.16.0.1 / 192.168.1.1 / 169.254.1.1 / ::1 / fc00::1 / fe80::1` → true；`8.8.8.8 / 1.1.1.1` → false。
6. **登记中断补偿（第十四轮复核）**：对已上传资源重复提交（409 `kb.duplicate_document`）时不得删除仍被原文档引用的资源；模拟入队失败提交新文件 → 接口 500、文档 `status=4` 且无引用残留对象；URL 提交入队失败同理（`parse_cache` 与 `parsed/` 对象无引用则清理）。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_submit_test`
Expected: FAIL。

- [ ] **Step 3: 实现上传接入、`url_fetch.rs` 与两个提交分支**

- aetherupload：群组名 `kb`（**不含下划线**），目录 `{storage_dir}/kb` 启动前确保存在；`AppState::kb_aether` 构造失败拒绝启动（与 admin 头像一致）；preprocess / chunk 路由只要求 `AppAuth` + kb 成员校验（**不要**挂 aetherupload 自带公开路由，理由同 admin 头像实现）。
- 对象存储接入：按 `[storage] driver = local` 用 `ai_index::storage::LocalStore::new(dir)`；`AppState` 增加 `storage: Arc<dyn ObjectStore>`（M2-6 已提供 `LocalStore`）；`s3` 驱动在 M4-4 分布式任务补上（对接自研 oss，S3 兼容）。
- SSRF 防护实现要点：先 `url::Url::parse`（加 `url = "2"` 依赖）取 host/port；IP 字面量直接判；域名用 `tokio::net::lookup_host` 解析全部地址逐一判；请求用独立 `reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(...)`。

- [ ] **Step 4: 跑测试确认通过**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p bee_admin --test platform_submit_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/Cargo.toml admin/src admin/tests/platform_submit_test.rs
git commit -m "feat: add chunked document upload and ssrf-safe url submission"
```

---

### Task M2-12: `ai_worker` 入库流水线（解析缓存 → 分块 → 嵌入 → Qdrant）与消费主循环

**Files:**
- Create: `crates/ai_worker/src/pipeline.rs`、`crates/ai_worker/src/main.rs`（替换空 main）
- Modify: `crates/ai_worker/src/lib.rs`、`crates/ai_worker/Cargo.toml`（加 `bee_orm`（`mysql`, `chrono`）、`encryptable-rust`、`md-5`）
- Create: `crates/ai_worker/tests/pipeline_test.rs`

**Interfaces:**
- Consumes: `ai_core::{parse::*, chunk::*, sparse::*}`、`ai_llm::Gateway::embed`、`ai_index::{QdrantIndex, ObjectStore, LocalStore}`、`ai_store::models::*`、`queue::Job`。
- Produces:
  - `pipeline::{WorkerCtx, JobError, handle}`：
    - `pub struct WorkerCtx { pub db: bee_orm::pool::mysql::Pool, pub redis: redis::aio::ConnectionManager, pub gateway: ai_llm::Gateway, pub index: ai_index::QdrantIndex, pub store: Arc<dyn ObjectStore>, pub conf: WorkerConf }`
    - `pub enum JobError { Retry(String), Fatal(String) }`
    - `pub async fn handle(ctx: &WorkerCtx, job: &Job) -> Result<(), JobError>`
  - 并发锁：`handle` 入口按任务取 Redis 锁 `{prefix}lock:{doc|chunk|summary}:{ref_id}`（`SET key token NX EX 600`）；拿不到锁 → 直接 `Ok(())` 跳过并**不 ACK 该消息**（保留 pending，仅当 `kb_job.status=2` 已完成时 ACK，交由持锁者完成）；处理结束 / 失败时用 token 校验后释放（`DEL`，或留待 TTL 过期）。
  - 租约心跳（第六轮复核）：处理期间启动心跳任务，每 `[queue] heartbeat_secs`（默认 60）执行：Lua 校验锁 token 后 `PEXPIRE` 锁续期 + `UPDATE kb_job SET updated_at = NOW() WHERE id = ? AND status = 1`；完成 / 失败停止心跳；解析与嵌入可能超过 reclaim 阈值时靠心跳保持存活。
  - 处理 `Ingest` / `Reindex`：
    1. 读 `kb_document`、`knowledge_base`、`llm_model(kind=embedding)`、`llm_provider`；解密 `api_key_enc`（照 admin `crypto.rs` 的 encryptable Guard 用法，密钥 `conf.encrypt_key`）。
    2. 取原文：`file` → `store.get(source_key)` + `kind_from_filename(title, mime)`；`note` → 文本；`qa` → 解析 JSON `{question, answer}` → `chunk_qa`（跳过 parse_cache）；`url` → 查 `parse_cache` 取解析产物。
    3. 解析（非 qa）：查 `parse_cache(org_id, content_md5)` status=ready → 读 `parsed_object_key` 的 Markdown；（解析步骤外层包 `tokio::time::timeout`，超时取 `[rag] parse_timeout_secs` 默认 120 秒，超时 → `Fatal("解析超时")`，第六轮复核）；否则 `parse_bytes` → 写 `parsed/{org_id}/{content_md5}.md` → upsert parse_cache ready；`ParseError::NeedsOcr` → 文档 `status=4, error="需要 OCR，v1 不支持"` 并返回 `Fatal`；其余解析错误 → `status=4, error=可读原因` + `Fatal`。**解析在 `tokio::task::spawn_blocking` 中执行**（CPU 密集，不阻塞 tokio 线程）。
    4. 文档 `status=1 parsing`；分块（`ChunkConfig` 来自 KB `chunk_config`，`chunk_document` 也放进 `spawn_blocking`）；空结果 → `status=4, error="文档没有可索引的文本"` + `Fatal`。
    5. **版本守卫（第五轮复核）**：阶段 1 / 5 / 9 / 10 前重读 `kb_document`，要求存在、`version ==` job payload 的 `version` 且 `status IN (1,2)`，否则直接返回 `Ok(())` 放弃（不写任何数据）；记录本次插入的 chunk_id 集合用于回滚清理。替换旧数据：删该文档旧 `kb_chunk` 行 + `index.delete_points`（org_id + kb_id + doc_id）；插新 `kb_chunk`（`content_hash = md5(content)` 十六进制）；文档 `status=2 indexing, chunk_count=…`。
    6. 嵌入前截断：若模型 `context_length > 0` 且 `estimate_tokens(content) > model.context_length`，按字符截断到不超过该上限（记 `tracing::warn`）再送去嵌入，避免上游 400 / 隐式截断。
    7. 嵌入：按 32 块一批；单块先查 Redis 缓存 `{prefix}emb:{model_id}:{content_hash}`（存 JSON `[f32]`，TTL 7 天），未命中调用 `gateway.embed`（批内未命中文本），回填缓存。
    8. 用量记账：每篇文档嵌入完成后写 embedding 用量（调用 M2-8 的 `ai_store::usage::record_usage`：插 `usage_log(kind='embedding', org_id, user_id=doc.created_by, model_id, prompt_tokens=Σ estimate_tokens(实际送去嵌入的文本，截断后), completion_tokens=0, ref_id=doc_id)` + upsert `usage_daily` 同键累加 requests / prompt_tokens，**两写在同一 DB 事务内**）；上游不返回 token 时按估算记账，使嵌入消耗进入组织月度配额与费用统计。
    9. `ensure_collection(model_id, model.dimension)`；构建点 `{id: chunk_id, dense, sparse: sparse_encode(content)（在 spawn_blocking 里算）, payload:{org_id, kb_id, doc_id, chunk_id, enabled:true, content_hash}}` 批量 upsert（每批 64）。
    10. 文档终态（条件回写）：`UPDATE kb_document SET status=3, error='', chunk_count=?, token_count=?, updated_at=NOW() WHERE id=? AND version=? AND status IN (1,2)`；受影响 0 行或守卫失败 → 只按**本次插入的 chunk_id** 清理 MySQL `kb_chunk` 行与 Qdrant 点（按点 id，不按 `doc_id`，避免误删新版本）后返回 `Ok(())`。
    - 上游 / Redis / Qdrant / DB 瞬时错误 → 返回 `JobError::Retry(msg)`（文档状态保留当前值）；`Reindex` 与 `Ingest` 共用同一实现。
  - 处理 `ChunkReembed`（payload `{"chunk_id":…}`）：查 chunk + doc + kb + 模型；按模型上限截断后嵌入该块 → **upsert 前确认 `kb_chunk` 仍存在且所属文档版本未变（第五轮复核）** → `sparse_encode` → upsert 同 id 点（payload `enabled` 取 chunk.enabled）；同时记一条 `kind='embedding'` 的用量（`ref_id=chunk_id`，tokens 估算）。
  - 处理 `Summarize`：M3-8 实现（本任务对 `Summarize` 返回 `Err(JobError::Fatal("summarize 未实现".into()))` 会在 M3-8 被替换——**不允许**保留此分支到 M3-8 之后；M2 期间队列里不会出现 Summarize）。
  - `ai_worker/src/main.rs`：读取 `AK_CONF`（默认 `conf/app.conf`）→ `WorkerConf::from_ini` → `tracing_subscriber` 初始化 → `ai_store::snowflake::init(conf.snowflake_worker, conf.snowflake_dc)`（worker 插入 `kb_chunk` 等行需要发号）→ 连 MySQL（bee_orm Pool，参照 admin 建池方式）/Redis/Qdrant/LocalStore → `QueueConsumer::new` → 启动恢复：把 `kb_job` 中 `status=1 AND updated_at < NOW() - INTERVAL 10 MINUTE` 的行重置为 `status=0` 并按 `payload/idempotency_key` 重新 `XADD`（回写 `stream_entry_id`）→ 循环：`read_next(5000)` → 以 `[queue] worker_concurrency`（默认 2）的信号量并发处理任务（每任务独立 tokio task）→ 成功 `handle` → 更新 `kb_job(status=2)`（或 `3`+error）并 `ack`；`Retry` → `retry_or_dead`（带退避：按 `next_attempt_at` 延迟经 `enqueue_due_delayed` 重投，第七轮复核）；`Dead` 时把 `kb_job` 置 `status=3, error=…, attempts=…`；每空闲约 30 秒调一次 `reclaim_stale(5 * 60 * 1000)` 收回崩溃消费者的 pending 消息并同样处理；每空闲约 1 小时调一次 `pipeline::sweep_orphans(&ctx)`（第十四轮复核）；收到 `Ctrl-C` 退出循环。
  - **孤儿对象清扫（第十四轮复核）**：`pipeline::sweep_orphans(ctx: &WorkerCtx) -> Result<usize, JobError>`：用 `store.list_prefix` 列出 `raw/`、`parsed/`、`kb/`（跳过 aetherupload 临时 / 分片目录）中 `last_modified` 早于宽限期（常量 `ORPHAN_GRACE_SECS = 86400`，测试可注入）的对象；`raw/` 与 `kb/` 查 `kb_document WHERE source_key = ?`，`parsed/` 查 `parse_cache WHERE parsed_object_key = ?`，无引用才 `store.delete(key)`（删前复查）；每轮最多 200 个，记日志与计数；覆盖接口中断（上传完成未登记、写对象后 DB 失败、进程崩溃）留下的孤儿对象。

- [ ] **Step 1: 写失败的集成测试 `pipeline_test.rs`（守卫：`BEE_ADMIN_DB_DSN` 指向 `_test` 库、`AK_TEST_REDIS_URL`、`AK_TEST_QDRANT_URL` 全部设置，否则 `return`）**

测试内：执行 `ai_store::schema::statements()` 建表（DROP 后重建相关表）；插入 llm_provider（base_url = 本测试起的 mock embedding axum 服务，返回固定 4 维向量）/llm_model/org/kb（`chunk_config` 用 60 token 小块）/doc（note 文本 "第一段内容。\n\n第二段内容。" 等）；构造 `WorkerCtx` 调 `handle(Ingest)`。断言：
1. 文档 `status=3 ready`，`chunk_count ≥ 1`，`kb_chunk` 行存在且 token_count 与 estimate 一致。
2. Qdrant `search_dense`（mock 同维向量）能搜到该 chunk 的点；payload `enabled=true, org_id, kb_id, doc_id, chunk_id` 正确。
3. 再调一次 `handle`（模拟重投递）→ `kb_chunk` 行数与 Qdrant 点数不增加（幂等）。
4. 改写 doc 文本后 `handle(Reindex)` → 旧 chunk 消失、新 chunk 生效（点数 = 新块数）。
5. 用 `fixtures/scanned.pdf` 建 file 文档（先 `store.put(raw_key, bytes)`）→ `handle` 返回 `Fatal` 且文档 `status=4`、`error` 含「OCR」。
6. 去掉 mock 服务（base_url 指向未监听端口）→ 返回 `Retry`。
7. 嵌入缓存：第二次 `handle` 同内容时 mock embedding 请求计数不增加（用 `AtomicUsize`）。
8. 并发锁：对同一新文档 `tokio::join!` 并发调用两次 `handle`（mock embedding 延迟 100ms）→ 只有一份 `kb_chunk` 与一套 Qdrant 点，另一次快速返回 `Ok(())`（拿到锁前跳过）。
9. **删除中处理**：mock embedding 阻塞期间删除文档行 → handle 返回后该 `doc_id` 无 `kb_chunk` 行、无 Qdrant 点（第五轮复核）。
10. **旧版本 reindex 晚到**：文档 `version+1` 并完成新版本后，用旧 version 的 job 调 `handle` → 新块 / 点数与 `status` 不被覆盖。
11. **换配置期间旧任务**：旧模型 job 晚到不写回旧 collection、不改状态。
12. **慢任务心跳**：把测试心跳 / reclaim 阈值调小、mock embedding 耗时超过阈值 → 锁被续期、`kb_job.updated_at` 刷新、重复投递拿不到锁且消息保持 pending（未 ACK）。
13. **解析超时**：`parse_timeout_secs=0`（或极短）→ 文档 failed 且原因含「解析超时」。
14a. **失败退避（第七轮复核）**：mock embedding 返回 500 触发 `Retry` → 第一次失败后 `kb_job.next_attempt_at` 在 `now + retry_backoff_secs[0]` 附近，退避窗口内 `enqueue_due_delayed` 不投递；把 `next_attempt_at` 拨到过去后到期扫描重新入队，重试耗尽后 `kb_job.status=3` 且 `{stream}:dead` 有记录。
14. **嵌入用量记账**：第一次 `handle` 完成后 `usage_log` 存在 `kind='embedding'` 行（`prompt_tokens` = 估算嵌入输入 token 之和、`completion_tokens=0`、`model_id / org_id / ref_id` 正确）且 `usage_daily` 对应键 `requests+1`；再跑一次 `Reindex` 用量继续累加。
15. **孤儿对象清扫（第十四轮复核）**：在 `store` 放 `raw/`、`parsed/`、`kb/` 各一个无引用对象（mtime 拨到 2 天前）、一个晚于宽限期的无引用对象、一组有 `kb_document` / `parse_cache` 引用的对象 → 调 `sweep_orphans`（宽限期注入 0 / 小值）→ 仅超期且无引用的 3 个被删除，引用对象与宽限期内对象保留；重跑返回 0。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 AK_TEST_QDRANT_URL=http://127.0.0.1:6333 cargo test -p ai_worker --test pipeline_test`
Expected: 编译失败。

- [ ] **Step 3: 实现 `pipeline.rs` 与 `main.rs`**

- **panic 隔离（第十二轮复核）**：每个任务外层捕获 panic（`catch_unwind` 或 `JoinError` 判定）→ 按可重试失败记 `kb_job.last_error` 并重试 / 死信，worker 进程不退出；测试：故意触发解析 panic 后任务变 retry 且 worker 继续消费下一任务。

- DB 读写用 bee_orm Pool 的 `query/execute`（原生 SQL + 绑定参数，参考 admin 现有写法）；不依赖 admin 的 `AppState`。
- 文档状态更新统一 `UPDATE kb_document SET status=?, error=?, chunk_count=?, token_count=?, updated_at=NOW() WHERE id=?`。

- [ ] **Step 4: 跑测试确认通过**

Run: 同上 + `cargo check -p ai_worker`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_worker
git commit -m "feat(ai_worker): implement ingest pipeline and consumer loop"
```

---

### Task M2-13: 分块管理 API 与检索测试 API

**Files:**
- Create: `admin/src/api/v1/app/chunks.rs`、`admin/src/retrieval.rs`、`admin/src/llm_gate.rs`（最小版：`load_embedding_model`）
- Modify: `admin/src/api/v1/app/mod.rs`、`admin/src/api/v1/app/documents.rs`（`retry`/`reindex` 端点补全）、`admin/src/main.rs`
- Create: `admin/tests/platform_retrieval_test.rs`

**Interfaces:**
- Consumes: `ai_index::qdrant::QdrantIndex`、`ai_llm::Gateway`、`ai_core::{sparse::sparse_encode, fusion::{rrf_merge, Scored}, retrieval::RetrievalConfig}`、`ai_store::models::*`、`job_queue::enqueue_job`。
- Produces:
  - `api/v1/app/chunks.rs`：`GET /api/v1/app/documents/{doc_id}/chunks?page&size`、`POST /api/v1/app/documents/{doc_id}/chunks {content, heading_path?}`、`PUT /api/v1/app/chunks/{chunk_id} {content, expected_content_hash}`、`PUT /api/v1/app/chunks/{chunk_id}/enabled {enabled}`、`DELETE /api/v1/app/chunks/{chunk_id}`。写操作要求 `require_admin`；读要求 `require_member`。
    - 分块防呆（第十五轮复核）：`GET .../chunks` 每项返回 `content_hash`；`PUT /chunks/{id}` 必须带 `expected_content_hash`，与当前 `content_hash` 不一致 → 409 `chunk.version_conflict`（不写库、不入队）；`content` trim 后为空或超长（> 100000 字符）→ 400；内容与当前相同 → 200 no-op（不重算、不入队）；测试覆盖并发覆盖与空内容。
    - 编辑 / 新增：更新/插入 `kb_chunk`（重算 `content_hash`、`token_count`）并 `enqueue_job(ChunkReembed, org_id, chunk_id, payload={"chunk_id":chunk_id}, idempotency_key="chunk:{chunk_id}:{content_hash}")`。
    - 启停：更新 `kb_chunk.enabled` + `index.set_chunk_enabled(embedding_model_id, chunk_id, enabled)`（同步调用；失败 → 500 且行不变）。
    - 删除：先 `index.delete_points(filter{chunk_id:Some(id), …})` 再删行。
  - `admin/src/llm_gate.rs`（最小版）：`pub async fn load_embedding_model(state: &AppState, model_id: i64) -> Result<(LlmModel, LlmProvider, ai_llm::ProviderConfig), ApiError>`：读模型/供应商、解密 api_key（复用 admin `crypto` 的 encryptable Guard）；模型不存在或未启用 → 400 `kb.embedding_model_invalid`。
  - `admin/src/retrieval.rs`（M2 版）：`pub struct Timings { embed_ms, search_ms, fetch_ms, total_ms }`（`Serialize`）；`pub struct ScoredChunk { chunk_id: i64, doc_id: i64, doc_title: String, content: String, heading_path: String, score: f32 }`；`pub async fn hybrid_search_kb(state: &AppState, kb: &KnowledgeBase, query: &str, cfg: &RetrievalConfig) -> Result<(Vec<ScoredChunk>, Timings), ApiError>`：
    1. `load_embedding_model` → `Gateway::new(reqwest::Client::new()).embed(provider, model_name, &[query])` 取查询向量（计时）。
    2. `search_dense` 与 `search_sparse`（`sparse_encode(query)`）各取 `max(cfg.top_k * 4, 20)` 条，filter `{org_id: kb.org_id, kb_ids:[kb.id], enabled_only:true}`。
    3. `rrf_merge(&[dense, sparse], cfg.rrf_k, &[cfg.vector_weight, cfg.sparse_weight])` → 过滤 `score >= cfg.score_threshold` → 截断 `cfg.top_k`。
    4. 按 chunk_id 批量查 `kb_chunk`（`enabled=1 AND org_id=? AND kb_id=?`）并 join `kb_document.title`，按融合顺序输出（计时）。
  - `POST /api/v1/app/kbs/{kb_id}/retrieve-test {query, top_k?, config_override?}`：`require_member`；合并配置 = `RetrievalConfig::from_json_or_default(&org.default_retrieval_config).overlay(override)`（`top_k` 字段覆盖进 patch）；返回 `{results:[{chunk_id, doc_id, doc_title, content, heading_path, score}], timings}`（id 为 hashid；`chunk_id/doc_id` 短串）。

- [ ] **Step 1: 写失败的集成测试 `platform_retrieval_test.rs`（守卫：DSN + Redis + Qdrant + 测试内 mock embedding 服务）**

测试内插入 llm_provider（base_url=mock，返回固定 4 维向量）、llm_model(embedding, dim=4)、org、kb、doc、两条 chunk；用 `ai_index::QdrantIndex` 直接 upsert 两个点（向量分别与查询向量接近/远离）；调用 `POST /api/v1/app/kbs/{kb}/retrieve-test {query:"测试查询"}`。断言：
1. 200，`results` 非空，命中 chunk 顺序符合 RRF 预期；`timings` 含 `embed_ms/search_ms/fetch_ms/total_ms` 且为非负数。
2. `PUT /chunks/{id}/enabled {enabled:false}` → 再测不含该块；`enabled:true` 恢复。
3. `PUT /chunks/{id} {content:"新内容", expected_content_hash:"<当前 hash>"}` → chunk 行 `content`/`content_hash` 更新、产生一条 `chunk_reembed` 的 `kb_job`（status=0）；`POST /documents/{id}/chunks` 新增块成功后 chunk 数 +1；`DELETE /chunks/{id}` 后行删除且 Qdrant 该点删除（再次 retrieve-test 不含）。
4. B（非成员）调 retrieve-test → 404；member 调编辑分块 → 403。
5. 嵌入模型未启用（用 sqlx 把 enabled 置 0）→ 400 `kb.embedding_model_invalid`。
6. **分块防误（第十五轮复核）**：GET chunks 含 `content_hash`；用过期 `expected_content_hash` PUT → 409 `chunk.version_conflict` 且内容未变；空 / 纯空白内容 → 400；内容与当前相同 → 200 且不新增 `chunk_reembed` job。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… AK_TEST_QDRANT_URL=… cargo test -p bee_admin --test platform_retrieval_test`
Expected: FAIL。

- [ ] **Step 3: 实现 `llm_gate.rs`、`retrieval.rs`、`chunks.rs` 与 retrieve-test 路由**

- `admin/Cargo.toml` 增加 `ai_index = { path = "../crates/ai_index" }`（若尚未加）、`md-5`。
- `AppState` 增加 `qdrant: ai_index::qdrant::QdrantIndex`（按 `cfg.qdrant_url()` 构造；构造不需要连接）；`storage: Arc<dyn ObjectStore>` 已在 M2-11 加入，直接复用。

- [ ] **Step 4: 跑测试确认通过**

Run: 同上
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/Cargo.toml admin/src admin/tests/platform_retrieval_test.rs
git commit -m "feat: add chunk management APIs and retrieval test endpoint"
```

---

### Task M2-14: Flutter 知识库、文档与提交知识（含 aetherupload 2.0 分片客户端）

**Files:**
- Create: `app/lib/features/kb/{kb_list_page.dart,kb_create_page.dart,kb_detail_page.dart,doc_submit_sheet.dart,kb_repository.dart,models.dart}`
- Create: `app/lib/core/aether_upload.dart`
- Modify: `app/lib/core/router.dart`、`app/lib/features/home/home_page.dart`
- Create: `app/test/aether_upload_test.dart`、`app/test/kb_pages_test.dart`

**Interfaces:**
- Consumes: `/api/v1/app/kbs`、`/api/v1/app/kbs/{id}/documents`、`/api/v1/app/kb-upload/*`（[development-plan.md](development-plan.md) §3.1）。
- Produces:
  - `AetherUploadClient({required ApiClient api})`：`Future<UploadResult> upload({required String fileName, required Uint8List bytes, required int kbId})`——按 aetherupload 协议 2.0：`POST /api/v1/app/kb-upload/preprocess`（multipart/form-data：`kb_id`、`filename`、`size`）→ 若响应为秒传命中直接完成；否则按分片大小切片循环 `POST /api/v1/app/kb-upload/chunk`（multipart 带协议要求的字段；**字段名/顺序以 aetherupload-rust 文档与 `admin/web` 中头像分片上传实现为准**），返回可提交的 `resource_key`。
  - `KbRepository`：列表/创建/详情/文档列表/提交（qa/note/url/file）；file 提交前调用 `AetherUploadClient`。
  - 页面：知识库列表（按当前组织）、创建知识库（名称/描述/嵌入模型选择——来自 `GET /api/v1/app/models?org_id=` 的 embedding 类模型（M2-10 已提供）/分块策略默认值）、知识库详情：文档列表（标题/状态/失败原因/重试）、提交入口（文件/URL/QA/笔记四选一，显示上传进度与失败重试）。

- [ ] **Step 1: 写失败的单元测试 `aether_upload_test.dart`**

用 mock `ApiClient`（记录请求）：preprocess 返回需分片（chunk_size=4）→ 8 字节文件 → 收到 2 次 chunk 请求、内容拼接等于原文件；preprocess 返回秒传命中 → 不发 chunk 请求；chunk 中途失败 → 抛出异常且页面可重试；选择不支持扩展名 / 超大文件在 preprocess 前即被拦截；连点提交只触发一次上传；删除文档确认框显示标题后取消不调用删除接口。

- [ ] **Step 2: 运行确认失败**

Run: `cd app && flutter test test/aether_upload_test.dart`
Expected: FAIL。

- [ ] **Step 3: 实现客户端与页面**

- 协议细节对照 `admin/web` 里的头像分片上传前端实现（同一 aetherupload-rust 版本），Dart 侧字段名保持一致；MD5 用 `crypto` 包。
- 客户端防呆（第十五轮复核）：提交前校验 KB 名称（trim 后 1–64 字符）、QA 问题 / 答案非空、URL 为 http/https（不合法就地报错、不发请求）；选择文件后先校验扩展名白名单、大小 ≤ 50MB、非空，不通过直接提示不启动上传（服务端校验仍为权威）；上传 / 提交中禁用按钮防重复提交；上传中返回或切换页面弹确认，取消保留断点续传状态可重试；删除 KB / 文档确认框显示名称与影响数量（文档 / 分块数），危险按钮红色且默认焦点为取消；请求失败保留表单内容并在字段旁显示可读错误。
- `kb_detail_page.dart` 轮询文档列表（每 3 秒，页面可见时）刷新状态。

- [ ] **Step 4: 验证**

Run: `cd app && flutter analyze && flutter test`
Expected: 0 issues / All tests passed。

- [ ] **Step 5: Commit**

```bash
git add app
git commit -m "feat(app): add KB pages and aetherupload chunked client"
```

---

### Task M2-15: Flutter 文档详情（分块管理）与检索测试页

**Files:**
- Create: `app/lib/features/kb/{doc_detail_page.dart,retrieval_test_page.dart}`
- Modify: `app/lib/features/kb/kb_repository.dart`、`app/lib/core/router.dart`
- Create: `app/test/doc_detail_page_test.dart`

**Interfaces:**
- Consumes: `/api/v1/app/documents/{id}/chunks`、`/api/v1/app/chunks/{id}`、`/api/v1/app/chunks/{id}/enabled`、`/api/v1/app/kbs/{kb}/retrieve-test`。
- Produces: 文档详情页（分块分页列表：内容预览、heading_path、token_count、启停开关、编辑、删除、新增分块；顶部按钮：重试 / 重建索引 / 状态显示）；检索测试页（query 输入、top_k 选择、结果列表：分数、标题、heading_path、片段、timings 分解）。

- [ ] **Step 1: 写失败的 widget 测试 `doc_detail_page_test.dart`**

mock repository：分块列表渲染 2 条；点启停开关调用接口并更新状态；点删除弹确认后调用接口并移除该行；点「检索测试」跳转路由；编辑提交带 `expected_content_hash`，模拟 409 时显示冲突提示与重载入口；内容未变时保存按钮禁用。

- [ ] **Step 2: 运行确认失败**

Run: `cd app && flutter test test/doc_detail_page_test.dart`
Expected: FAIL。

- [ ] **Step 3: 实现两个页面并接入路由**

分块编辑用底部弹层多行文本框；保存调用 PUT。检索测试结果用列表卡片展示，分数保留 4 位小数，timings 以 `embed / search / fetch / total` 毫秒展示。分块防呆（第十五轮复核）：编辑弹层从列表携带 `expected_content_hash` 提交，内容未变或 trim 后为空时保存按钮禁用；409 `chunk.version_conflict` 时提示「该分块已被他人修改」并提供重新加载；删除确认框显示片段摘要与「检索与引用将不再包含该块」，删除最后一个分块时额外提示「该文档将不再可被检索」；重建索引 / 重试前显示影响文档数并在进行中禁用。

- [ ] **Step 4: 验证**

Run: `cd app && flutter analyze && flutter test`
Expected: 0 issues / All tests passed。

- [ ] **Step 5: Commit**

```bash
git add app
git commit -m "feat(app): add chunk management and retrieval test screens"
```
