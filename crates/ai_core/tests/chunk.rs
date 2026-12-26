use ai_core::chunk::{ChunkConfig, ChunkStrategy, chunk_document, chunk_qa, estimate_tokens};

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
    let cfg = ChunkConfig {
        min_tokens: 1,
        ..ChunkConfig::default()
    };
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
    let md = format!(
        "# A\n\n{}",
        (0..12).map(para).collect::<Vec<_>>().join("\n\n")
    );
    let cfg = ChunkConfig {
        target_tokens: 200,
        overlap_tokens: 100,
        min_tokens: 50,
        max_tokens: 250,
        strategy: ChunkStrategy::Structural,
    };
    let chunks = chunk_document(&md, &cfg);
    assert!(chunks.len() >= 3);
    for c in &chunks {
        assert!(
            c.token_count <= cfg.max_tokens,
            "chunk {} 超长: {}",
            c.ordinal,
            c.token_count
        );
        assert!(c.token_count >= cfg.min_tokens);
    }
    // 相邻块存在重叠：前一块的最后一段出现在后一块里
    let tail = chunks[0].content.rsplit("段落").next().unwrap();
    assert!(
        chunks[1].content.contains(&format!("段落{tail}")),
        "应包含前块尾段作为重叠"
    );
}

#[test]
fn table_is_kept_whole_and_oversized_table_repeats_header() {
    let table = "| 列A | 列B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |";
    let md = format!("# T\n\n前文。\n\n{table}\n\n后文。");
    let cfg = ChunkConfig {
        target_tokens: 400,
        overlap_tokens: 0,
        min_tokens: 1,
        max_tokens: 500,
        strategy: ChunkStrategy::Structural,
    };
    let chunks = chunk_document(&md, &cfg);
    assert!(
        chunks
            .iter()
            .any(|c| c.content.contains("| 列A | 列B |") && c.content.contains("| 3 | 4 |")),
        "表格应完整保留在同一块"
    );

    let big = format!(
        "# T\n\n| 列A | 列B |\n| --- | --- |\n{}",
        (0..40)
            .map(|i| format!("| {i} | x |"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let cfg = ChunkConfig {
        target_tokens: 60,
        overlap_tokens: 0,
        min_tokens: 1,
        max_tokens: 80,
        strategy: ChunkStrategy::Structural,
    };
    let parts = chunk_document(&big, &cfg);
    assert!(parts.len() > 1);
    assert!(
        parts.iter().all(|c| c.content.contains("| 列A | 列B |")),
        "拆表时每块都要带表头"
    );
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
