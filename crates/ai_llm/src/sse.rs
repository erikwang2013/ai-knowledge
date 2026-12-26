//! SSE 解析与流式响应封装（OpenAI 兼容 / Anthropic 共用）。

use std::collections::VecDeque;

use bytes::Bytes;
use futures_util::stream::{self, BoxStream, StreamExt};
use reqwest::Response;

use crate::error::LlmError;
use crate::types::ChatDelta;

pub type ByteStream = BoxStream<'static, Result<Bytes, reqwest::Error>>;
pub type ChatStream = BoxStream<'static, Result<ChatDelta, LlmError>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// 按字节缓冲解析 SSE 事件（避免 UTF-8 多字节字符被 chunk 边界切开）。
#[derive(Default)]
pub struct SseDecoder {
    buf: Vec<u8>,
}

impl SseDecoder {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf
            .extend(chunk.iter().copied().filter(|b| *b != b'\r'));
        let mut out = Vec::new();
        while let Some(pos) = self.buf.windows(2).position(|w| w == b"\n\n") {
            let block: Vec<u8> = self.buf.drain(..pos + 2).take(pos).collect();
            if let Some(ev) = parse_block(&block) {
                out.push(ev);
            }
        }
        out
    }

    pub fn finish(&mut self) -> Option<SseEvent> {
        if self.buf.is_empty() {
            return None;
        }
        let block = std::mem::take(&mut self.buf);
        parse_block(&block)
    }
}

fn parse_block(block: &[u8]) -> Option<SseEvent> {
    let text = String::from_utf8_lossy(block);
    let mut event = None;
    let mut data_lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("event:") {
            event = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    if event.is_none() && data_lines.is_empty() {
        return None;
    }
    Some(SseEvent {
        event,
        data: data_lines.join("\n"),
    })
}

pub trait SseHandler: Send {
    fn on_event(&mut self, ev: SseEvent) -> Vec<Result<ChatDelta, LlmError>>;
    fn on_eof(&mut self) -> Vec<Result<ChatDelta, LlmError>>;
}

struct StreamState {
    inner: ByteStream,
    decoder: SseDecoder,
    handler: Box<dyn SseHandler>,
    queue: VecDeque<Result<ChatDelta, LlmError>>,
    done: bool,
}

/// 把 HTTP 响应体转换为 `ChatDelta` 事件流。
pub fn stream_from_response(resp: Response, handler: impl SseHandler + 'static) -> ChatStream {
    let state = StreamState {
        inner: resp.bytes_stream().boxed(),
        decoder: SseDecoder::default(),
        handler: Box::new(handler),
        queue: VecDeque::new(),
        done: false,
    };
    stream::unfold(state, |mut st| async move {
        loop {
            if let Some(item) = st.queue.pop_front() {
                return Some((item, st));
            }
            if st.done {
                return None;
            }
            match st.inner.next().await {
                Some(Ok(bytes)) => {
                    for ev in st.decoder.push(&bytes) {
                        for res in st.handler.on_event(ev) {
                            st.queue.push_back(res);
                        }
                    }
                }
                Some(Err(e)) => {
                    st.queue.push_back(Err(LlmError::Upstream(e.to_string())));
                    st.done = true;
                }
                None => {
                    st.done = true;
                    if let Some(ev) = st.decoder.finish() {
                        for res in st.handler.on_event(ev) {
                            st.queue.push_back(res);
                        }
                    }
                    for res in st.handler.on_eof() {
                        st.queue.push_back(res);
                    }
                }
            }
        }
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_split_events_and_utf8_boundaries() {
        let mut d = SseDecoder::default();
        let ev1 = b"event: message\ndata: {\"t\":\"";
        let ev1b = "你\"}\n\n".as_bytes();
        assert!(d.push(ev1).is_empty());
        let events = d.push(ev1b);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].data, "{\"t\":\"你\"}");
        assert!(d.push(b": ping\n\n").is_empty());
        assert_eq!(d.push(b"data: a\ndata: b\n\n")[0].data, "a\nb");
    }
}
