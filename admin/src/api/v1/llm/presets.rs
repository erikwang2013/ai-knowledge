//! 国内外主流模型供应商预设：新建供应商时一键带入地址与常用模型，仍可手动修改。

use serde_json::{Value, json};

fn model(name: &str, kind: &str, dimension: i32, context: i32, max_output: i32) -> Value {
    json!({
        "model_name": name,
        "kind": kind,
        "dimension": dimension,
        "context_length": context,
        "max_output": max_output,
    })
}

pub fn presets() -> Value {
    json!([
        {
            "key": "openai",
            "name": "OpenAI",
            "region": "international",
            "kind": "openai_compatible",
            "base_url": "https://api.openai.com/v1",
            "models": [
                model("gpt-4o-mini", "chat", 0, 128000, 16384),
                model("gpt-4o", "chat", 0, 128000, 16384),
                model("text-embedding-3-small", "embedding", 1536, 8191, 0),
                model("text-embedding-3-large", "embedding", 3072, 8191, 0),
            ],
        },
        {
            "key": "anthropic",
            "name": "Anthropic Claude",
            "region": "international",
            "kind": "anthropic",
            "base_url": "https://api.anthropic.com/v1",
            "models": [
                model("claude-sonnet-5", "chat", 0, 200000, 8192),
                model("claude-haiku-4-5-20251001", "chat", 0, 200000, 8192),
                model("claude-opus-5", "chat", 0, 200000, 8192),
            ],
        },
        {
            "key": "gemini",
            "name": "Google Gemini",
            "region": "international",
            "kind": "openai_compatible",
            "base_url": "https://generativelanguage.googleapis.com/v1beta/openai",
            "models": [
                model("gemini-2.5-flash", "chat", 0, 1048576, 65536),
                model("gemini-2.5-pro", "chat", 0, 1048576, 65536),
                model("text-embedding-004", "embedding", 768, 2048, 0),
            ],
        },
        {
            "key": "openrouter",
            "name": "OpenRouter",
            "region": "international",
            "kind": "openai_compatible",
            "base_url": "https://openrouter.ai/api/v1",
            "models": [
                model("openai/gpt-4o-mini", "chat", 0, 128000, 16384),
                model("google/gemini-2.5-flash", "chat", 0, 1048576, 65536),
            ],
        },
        {
            "key": "groq",
            "name": "Groq",
            "region": "international",
            "kind": "openai_compatible",
            "base_url": "https://api.groq.com/openai/v1",
            "models": [
                model("llama-3.3-70b-versatile", "chat", 0, 128000, 32768),
                model("llama-3.1-8b-instant", "chat", 0, 128000, 8192),
            ],
        },
        {
            "key": "mistral",
            "name": "Mistral AI",
            "region": "international",
            "kind": "openai_compatible",
            "base_url": "https://api.mistral.ai/v1",
            "models": [
                model("mistral-large-latest", "chat", 0, 128000, 8192),
                model("mistral-small-latest", "chat", 0, 128000, 8192),
                model("mistral-embed", "embedding", 1024, 8192, 0),
            ],
        },
        {
            "key": "xai",
            "name": "xAI Grok",
            "region": "international",
            "kind": "openai_compatible",
            "base_url": "https://api.x.ai/v1",
            "models": [
                model("grok-4", "chat", 0, 256000, 16384),
                model("grok-3-mini", "chat", 0, 131072, 16384),
            ],
        },
        {
            "key": "deepseek",
            "name": "DeepSeek 深度求索",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.deepseek.com/v1",
            "models": [
                model("deepseek-chat", "chat", 0, 64000, 8192),
                model("deepseek-reasoner", "chat", 0, 64000, 32768),
            ],
        },
        {
            "key": "qwen",
            "name": "通义千问（阿里云百炼）",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "models": [
                model("qwen-plus", "chat", 0, 131072, 8192),
                model("qwen-max", "chat", 0, 32768, 8192),
                model("qwen-turbo", "chat", 0, 1000000, 8192),
                model("text-embedding-v4", "embedding", 1024, 8192, 0),
            ],
        },
        {
            "key": "zhipu",
            "name": "智谱 GLM",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://open.bigmodel.cn/api/paas/v4",
            "models": [
                model("glm-4.5", "chat", 0, 131072, 8192),
                model("glm-4-flash", "chat", 0, 131072, 8192),
                model("embedding-3", "embedding", 2048, 8192, 0),
            ],
        },
        {
            "key": "moonshot",
            "name": "Kimi（月之暗面）",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.moonshot.cn/v1",
            "models": [
                model("moonshot-v1-8k", "chat", 0, 8192, 4096),
                model("moonshot-v1-32k", "chat", 0, 32768, 4096),
            ],
        },
        {
            "key": "doubao",
            "name": "豆包（火山方舟）",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://ark.cn-beijing.volces.com/api/v3",
            "models": [
                model("doubao-1-5-pro-32k-250115", "chat", 0, 32768, 4096),
                model("doubao-embedding-text-240715", "embedding", 2560, 4096, 0),
            ],
        },
        {
            "key": "minimax",
            "name": "MiniMax",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.minimaxi.com/v1",
            "models": [
                model("MiniMax-Text-01", "chat", 0, 1000000, 8192),
                model("MiniMax-M2", "chat", 0, 204800, 8192),
            ],
        },
        {
            "key": "qianfan",
            "name": "百度千帆（文心一言）",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://qianfan.baidubce.com/v2",
            "models": [
                model("ernie-4.0-8k", "chat", 0, 8192, 2048),
                model("ernie-3.5-8k", "chat", 0, 8192, 2048),
            ],
        },
        {
            "key": "hunyuan",
            "name": "腾讯混元",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.hunyuan.cloud.tencent.com/v1",
            "models": [
                model("hunyuan-turbos-latest", "chat", 0, 131072, 8192),
                model("hunyuan-standard", "chat", 0, 32768, 4096),
                model("hunyuan-embedding", "embedding", 1024, 8192, 0),
            ],
        },
        {
            "key": "siliconflow",
            "name": "硅基流动 SiliconFlow",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.siliconflow.cn/v1",
            "models": [
                model("deepseek-ai/DeepSeek-V3", "chat", 0, 65536, 8192),
                model("Qwen/Qwen2.5-72B-Instruct", "chat", 0, 32768, 8192),
                model("BAAI/bge-m3", "embedding", 1024, 8192, 0),
                model("BAAI/bge-reranker-v2-m3", "rerank", 0, 8192, 0),
            ],
        },
        {
            "key": "baichuan",
            "name": "百川智能",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.baichuan-ai.com/v1",
            "models": [
                model("Baichuan4-Turbo", "chat", 0, 32768, 4096),
                model("Baichuan4-Air", "chat", 0, 32768, 4096),
            ],
        },
        {
            "key": "lingyiwanwu",
            "name": "零一万物 Yi",
            "region": "domestic",
            "kind": "openai_compatible",
            "base_url": "https://api.lingyiwanwu.com/v1",
            "models": [
                model("yi-lightning", "chat", 0, 16384, 4096),
                model("yi-large", "chat", 0, 32768, 4096),
            ],
        },
        {
            "key": "ollama",
            "name": "Ollama（本地部署）",
            "region": "local",
            "kind": "ollama",
            "base_url": "http://127.0.0.1:11434/v1",
            "models": [
                model("qwen2.5", "chat", 0, 32768, 4096),
                model("llama3.2", "chat", 0, 131072, 4096),
                model("nomic-embed-text", "embedding", 768, 8192, 0),
            ],
        },
        {
            "key": "vllm",
            "name": "vLLM / 本地 OpenAI 兼容服务",
            "region": "local",
            "kind": "openai_compatible",
            "base_url": "http://127.0.0.1:8000/v1",
            "models": [
                model("Qwen/Qwen2.5-7B-Instruct", "chat", 0, 32768, 4096),
            ],
        },
    ])
}
