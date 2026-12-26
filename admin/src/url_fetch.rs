//! URL 抓取（SSRF 防护）：仅 http/https、解析结果全部 IP 校验、禁重定向、大小/类型上限。
//! 网页正文交给 `ai_core::parse` 转 Markdown，供 `documents` 的 URL 提交分支落 parse_cache。

use std::net::IpAddr;
use std::time::Duration;

use ai_core::parse::{self, SourceKind};
use url::{Host, Url};

pub struct FetchedPage {
    pub final_url: String,
    pub markdown: String,
    pub title: Option<String>,
}

#[derive(Debug)]
pub enum UrlFetchError {
    Blocked(String),
    FetchFailed(String),
    TooLarge,
    UnsupportedType,
}

/// 响应体上限：网页正文 2 MiB 足够，超了直接拒绝（防内存放大）。
const MAX_BYTES: usize = 2 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// 保留地址：回环 / 私网 / 链路本地 / 唯一本地 / 未指定 / 组播 / 广播。
/// IPv4-mapped IPv6（`::ffff:a.b.c.d`）按内嵌 IPv4 判定，避免绕过。
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xffc0) == 0xfe80 // fe80::/10 link-local
                || (first & 0xfe00) == 0xfc00 // fc00::/7 unique-local
        }
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// `allow_loopback`（`[rag] allow_loopback_fetch`，仅测试/内网场景开启）只放行回环，
/// 其余保留网段照拦 —— 不能因为开了这个开关就把私网/元数据地址也放出去。
fn allowed(ip: IpAddr, allow_loopback: bool) -> bool {
    !is_blocked_ip(ip) || (allow_loopback && is_loopback(ip))
}

fn blocked() -> UrlFetchError {
    UrlFetchError::Blocked("目标地址不被允许".into())
}

pub async fn fetch_page(url: &str, allow_loopback: bool) -> Result<FetchedPage, UrlFetchError> {
    let parsed = Url::parse(url).map_err(|e| UrlFetchError::Blocked(format!("URL 非法: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(UrlFetchError::Blocked("仅支持 http/https 地址".into()));
    }
    let host = parsed
        .host()
        .ok_or_else(|| UrlFetchError::Blocked("URL 缺少主机名".into()))?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    match host {
        Host::Ipv4(v4) => {
            if !allowed(IpAddr::V4(v4), allow_loopback) {
                return Err(blocked());
            }
        }
        Host::Ipv6(v6) => {
            if !allowed(IpAddr::V6(v6), allow_loopback) {
                return Err(blocked());
            }
        }
        Host::Domain(domain) => {
            let addrs: Vec<IpAddr> = tokio::net::lookup_host((domain, port))
                .await
                .map_err(|e| UrlFetchError::FetchFailed(format!("域名解析失败: {e}")))?
                .map(|a| a.ip())
                .collect();
            if addrs.is_empty() {
                return Err(UrlFetchError::FetchFailed("域名解析无结果".into()));
            }
            // 必须全部解析结果都允许：只查第一个会被多 A/AAAA 记录绕过
            if addrs.iter().any(|ip| !allowed(*ip, allow_loopback)) {
                return Err(blocked());
            }
        }
    }

    // shortcut: 校验与 reqwest 建连各自解析一次 DNS，存在 DNS rebinding TOCTOU 窗口；连接钉到已校验 IP 的完整方案在 M4-1 处理
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // 不走环境变量代理：代理会把连接转给别的地址，绕过上面的 IP 校验
        .no_proxy()
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| UrlFetchError::FetchFailed(format!("创建 HTTP 客户端失败: {e}")))?;
    let mut resp = client
        .get(parsed.clone())
        .send()
        .await
        .map_err(|e| UrlFetchError::FetchFailed(format!("抓取失败: {e}")))?;
    let status = resp.status();
    if status.is_redirection() {
        return Err(UrlFetchError::Blocked("不允许重定向".into()));
    }
    if !status.is_success() {
        return Err(UrlFetchError::FetchFailed(format!("目标站点返回 {status}")));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let kind = match content_type.as_str() {
        "text/html" | "application/xhtml+xml" => SourceKind::Html,
        "text/plain" => SourceKind::Text,
        "text/markdown" => SourceKind::Markdown,
        _ => return Err(UrlFetchError::UnsupportedType),
    };
    if resp.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err(UrlFetchError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| UrlFetchError::FetchFailed(format!("读取响应失败: {e}")))?
    {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err(UrlFetchError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    let doc = parse::parse_bytes(kind, &body)
        .map_err(|e| UrlFetchError::FetchFailed(format!("文档解析失败: {e}")))?;
    Ok(FetchedPage {
        final_url: parsed.to_string(),
        markdown: doc.markdown,
        title: doc.title,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocked(s: &str) -> bool {
        is_blocked_ip(s.parse().unwrap())
    }

    #[test]
    fn blocks_loopback_private_link_local_and_special_ranges() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "fc00::1",
            "fe80::1",
            "::",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            assert!(blocked(ip), "{ip} 应被拦截");
        }
    }

    #[test]
    fn allows_public_addresses() {
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "172.32.0.1",
            "::ffff:8.8.8.8",
            "2001:4860:4860::8888",
        ] {
            assert!(!blocked(ip), "{ip} 应放行");
        }
    }

    #[test]
    fn allow_loopback_only_exempts_loopback() {
        for ip in [
            "127.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "8.8.8.8",
            "::ffff:8.8.8.8",
        ] {
            assert!(
                allowed(ip.parse().unwrap(), true),
                "allow_loopback=true 应放行 {ip}"
            );
        }
        for ip in ["10.0.0.1", "169.254.1.1", "fe80::1", "fc00::1"] {
            assert!(
                !allowed(ip.parse().unwrap(), true),
                "allow_loopback=true 仍拦截 {ip}"
            );
        }
        for ip in ["127.0.0.1", "::1", "::ffff:127.0.0.1", "10.0.0.1"] {
            assert!(
                !allowed(ip.parse().unwrap(), false),
                "allow_loopback=false 拦截 {ip}"
            );
        }
    }
}
