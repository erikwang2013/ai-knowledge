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

/// 保留地址：回环 / 私网 / 链路本地 / 唯一本地 / 未指定 / 组播 / 广播 / CGNAT / 保留与文档段。
/// IPv4-mapped IPv6（`::ffff:a.b.c.d`）按内嵌 IPv4 判定，避免绕过。
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 IETF protocol assignments
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // 198.18.0.0/15 benchmarking
                || (o[0] == 192 && o[1] == 0 && o[2] == 2) // 192.0.2.0/24 TEST-NET-1
                || (o[0] == 198 && o[1] == 51 && o[2] == 100) // 198.51.100.0/24 TEST-NET-2
                || (o[0] == 203 && o[1] == 0 && o[2] == 113) // 203.0.113.0/24 TEST-NET-3
                || o[0] >= 240 // 240.0.0.0/4 reserved (includes 255.255.255.255)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            let second = v6.segments()[1];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xffc0) == 0xfe80 // fe80::/10 link-local
                || (first & 0xfe00) == 0xfc00 // fc00::/7 unique-local
                || (first == 0x2001 && second == 0x0db8) // 2001:db8::/32 documentation
                || (first == 0x0064 && second == 0xff9b) // 64:ff9b::/96 NAT64
                || first == 0x2002 // 6to4 (deprecated, may embed IPv4)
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

/// LLM 供应商地址规则：放行回环与私网（本机 / 局域网 Ollama），其余沿用 `is_blocked_ip`
/// （拦截链路本地/云元数据、未指定、组播、CGNAT、保留段等）。
/// 云元数据 IPv6 地址 `fd00:ec2::254` / `fd20:ce::254` 虽属 ULA 也显式拒绝。
pub fn llm_ip_allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || !is_blocked_ip(ip),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return llm_ip_allowed(IpAddr::V4(v4));
            }
            let seg = v6.segments();
            let metadata = seg == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254]
                || seg == [0xfd20, 0x00ce, 0, 0, 0, 0, 0, 0x0254];
            if metadata {
                return false;
            }
            v6.is_loopback() || (seg[0] & 0xfe00) == 0xfc00 || !is_blocked_ip(ip)
        }
    }
}

/// 校验 LLM 供应商 base_url：仅 http/https，域名在保存/测试时即解析，任一解析结果
/// 命中禁止网段即拒绝（防止用域名绕过 IP 字面量检查）。
pub async fn validate_llm_base_url(raw: &str) -> Result<(), String> {
    let parsed = Url::parse(raw).map_err(|e| format!("URL 非法: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持 http/https 地址".into());
    }
    let host = parsed.host().ok_or_else(|| "URL 缺少主机名".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    let check = |ip: IpAddr| -> Result<(), String> {
        if llm_ip_allowed(ip) {
            Ok(())
        } else {
            Err("目标地址不被允许（禁止链路本地、云元数据、未指定或组播地址）".into())
        }
    };
    match host {
        Host::Ipv4(v4) => check(IpAddr::V4(v4)),
        Host::Ipv6(v6) => check(IpAddr::V6(v6)),
        Host::Domain(domain) => {
            let addrs: Vec<IpAddr> = tokio::net::lookup_host((domain, port))
                .await
                .map_err(|e| format!("域名解析失败: {e}"))?
                .map(|a| a.ip())
                .collect();
            if addrs.is_empty() {
                return Err("域名解析无结果".into());
            }
            for ip in addrs {
                check(ip)?;
            }
            Ok(())
        }
    }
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
    // 域名解析通过后把连接钉到选中的已校验 IP，避免 reqwest 二次解析发生 DNS rebinding。
    let mut pinned: Option<(String, IpAddr)> = None;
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
            pinned = Some((domain.to_string(), addrs[0]));
        }
    }

    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // 不走环境变量代理：代理会把连接转给别的地址，绕过上面的 IP 校验
        .no_proxy()
        .timeout(TIMEOUT);
    if let Some((domain, ip)) = pinned {
        // 只覆盖 DNS 解析；URL 的 Host 头与 HTTPS SNI / 证书校验仍使用原域名
        builder = builder.resolve(&domain, std::net::SocketAddr::new(ip, port));
    }
    let client = builder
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
            "100.64.0.1",
            "100.127.255.254",
            "192.0.0.8",
            "198.18.0.1",
            "198.19.255.254",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "240.0.0.1",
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
            "100.63.255.255",
            "100.128.0.1",
            "198.20.0.1",
            "223.255.255.254",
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

    #[test]
    fn llm_ip_rule_allows_loopback_private_and_blocks_metadata() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "fc00::1",
            "fd12:3456::1",
            "8.8.8.8",
        ] {
            assert!(llm_ip_allowed(ip.parse().unwrap()), "{ip} 应放行");
        }
        for ip in [
            "169.254.169.254",
            "169.254.0.1",
            "fe80::1",
            "fd00:ec2::254",
            "fd20:ce::254",
            "::ffff:169.254.169.254",
            "0.0.0.0",
            "::",
            "224.0.0.1",
            "ff02::1",
            "100.100.100.200",
            "255.255.255.255",
        ] {
            assert!(!llm_ip_allowed(ip.parse().unwrap()), "{ip} 应拦截");
        }
    }

    #[tokio::test]
    async fn validate_llm_base_url_resolves_host_and_blocks_metadata() {
        for url in [
            "http://127.0.0.1:11434/v1",
            "http://10.0.0.5:8080/v1",
            "http://192.168.1.10/v1",
            "http://[::1]:11434/v1",
            "http://8.8.8.8/v1",
            "http://localhost:11434/v1",
        ] {
            assert!(validate_llm_base_url(url).await.is_ok(), "{url} 应放行");
        }
        for url in [
            "http://169.254.169.254/latest/meta-data",
            "http://[fd00:ec2::254]/latest/meta-data",
            "http://0.0.0.0/v1",
            "http://[::]/v1",
            "http://224.0.0.1/v1",
            "ftp://127.0.0.1/v1",
        ] {
            assert!(validate_llm_base_url(url).await.is_err(), "{url} 应拦截");
        }
    }

    /// 域名解析后把连接钉到已校验 IP：测试用 localhost 解析到本机监听端口，
    /// 验证 fetch_page 走 reqwest resolve 钉定路径能实际建连并取回页面。
    #[tokio::test]
    async fn resolves_domain_and_pins_connection_to_validated_loopback_ip() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("localhost:0")
            .await
            .expect("bind localhost");
        let port = listener.local_addr().expect("local addr").port();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut req = [0u8; 1024];
            let n = sock.read(&mut req).await.expect("read request");
            assert!(n > 0, "request should not be empty");
            let body = "<html><head><title>Pinned</title></head><body>pinned ok</body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.expect("write");
        });
        let url = format!("http://localhost:{port}/pinned");
        let page = fetch_page(&url, true)
            .await
            .expect("fetch pinned local page");
        assert_eq!(page.title.as_deref(), Some("Pinned"));
        assert!(page.markdown.contains("pinned ok"));
        server.await.expect("server task");
    }
}
