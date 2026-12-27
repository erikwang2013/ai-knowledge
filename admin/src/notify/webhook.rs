//! Webhook 投递：单次超时、HMAC 签名、发送前 DNS 封禁与 IP 钉定（F4-2 / F4-4）。
//!
//! 失败**不在本层重试**：首发失败落 `notify_delivery`，由 `notify_retry` 任务按
//! 1/5/15 分钟退避重投（F4-3）。

use super::config::is_blocked_ip;
use super::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::net::{IpAddr, SocketAddr};

/// 单次投递超时（施工图：「超时 + 重试 3 次」，重试已移到 `notify_retry`）。
const TIMEOUT_SECS: u64 = 5;
/// 发送前 DNS 解析的超时：解析卡住不能把事件任务一起挂死。
const RESOLVE_TIMEOUT_SECS: u64 = 5;

pub(super) const HEADER_TIMESTAMP: &str = "X-BRA-Timestamp";
pub(super) const HEADER_SIGNATURE: &str = "X-BRA-Signature";

/// 一次投递失败。`terminal` = 不许重投（发送时判定主机是链路本地/未指定，F4-4）。
pub(super) struct DeliveryError {
    pub(super) msg: String,
    pub(super) terminal: bool,
}

impl DeliveryError {
    fn retryable(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into(),
            terminal: false,
        }
    }
    fn terminal(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into(),
            terminal: true,
        }
    }
}

/// 发送前的主机判定结果。
enum Target {
    /// 校验通过。域名解析结果要钉到选中的已校验 IP（URL 的 Host/SNI 仍用原域名）；
    /// IP 字面量无需钉定（reqwest 直接用字面量建连）。
    Safe { pin: Option<(String, SocketAddr)> },
    /// 链路本地/未指定：终态失败，不重投。
    Blocked(String),
    /// 解析失败/超时/URL 不可用：按普通投递失败处理（可重投）。
    Unresolved(String),
}

/// 解析结果里只要有任一地址命中封禁，就返回那一个（F4-4 的「任一结果」口径）。
/// 纯函数，单测直接喂解析结果。
fn blocked_addr(ips: impl IntoIterator<Item = IpAddr>) -> Option<IpAddr> {
    ips.into_iter().find(|ip| is_blocked_ip(*ip))
}

/// 对一组解析结果做校验并生成要钉住的地址：任一命中封禁就整目标拒绝；
/// 全部放行时钉到第一个地址。纯函数，单测直接喂解析结果，不走 DNS。
fn pin_target(host: &str, port: u16, ips: impl IntoIterator<Item = IpAddr>) -> Target {
    let ips: Vec<IpAddr> = ips.into_iter().collect();
    if let Some(ip) = blocked_addr(ips.iter().copied()) {
        return Target::Blocked(format!(
            "Webhook 域名 {host} 解析到链路本地/未指定地址 {ip}"
        ));
    }
    match ips.first() {
        Some(ip) => Target::Safe {
            pin: Some((host.to_string(), SocketAddr::new(*ip, port))),
        },
        None => Target::Unresolved(format!("解析 {host} 无结果")),
    }
}

/// 发送前判定目标主机。IP 字面量直接判；域名用 tokio 解析（不再信任保存时的结论），
/// 随后把连接钉到已校验 IP，不给 reqwest 二次解析留 DNS rebinding 窗口。
async fn check_target(url: &str) -> Target {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return Target::Unresolved(format!("Webhook 地址无法解析: {url}"));
    };
    let Some(host) = parsed.host_str() else {
        return Target::Unresolved("Webhook 地址没有主机名".into());
    };
    // IPv6 的 host_str 带方括号（[fe80::1]），去掉后按 IP 字面量判
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = host.parse::<IpAddr>() {
        return if is_blocked_ip(ip) {
            Target::Blocked(format!("Webhook 主机 {ip} 是链路本地/未指定地址"))
        } else {
            Target::Safe { pin: None }
        };
    }

    let port = parsed.port_or_known_default().unwrap_or(80);
    match tokio::time::timeout(
        Duration::from_secs(RESOLVE_TIMEOUT_SECS),
        tokio::net::lookup_host((host, port)),
    )
    .await
    {
        Err(_) => Target::Unresolved(format!("解析 {host} 超时")),
        Ok(Err(e)) => Target::Unresolved(format!("解析 {host} 失败: {e}")),
        Ok(Ok(addrs)) => pin_target(host, port, addrs.map(|a| a.ip())),
    }
}

/// `sha256=hex(HMAC-SHA256(secret, ts + "." + body))`。签名对**实际发出的字节**算，
/// 所以 `body` 是序列化后的原文，不是再序列化一次。
fn sign(secret: &str, ts: u64, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC 支持任意长度密钥");
    mac.update(ts.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    format!(
        "sha256={}",
        crate::util::hex_lower(&mac.finalize().into_bytes())
    )
}

/// 投一个 JSON 体（**单次尝试**）。失败返回原因与是否终态。
pub(super) async fn post_webhook(
    url: &str,
    body: &Value,
    secret: &str,
) -> Result<(), DeliveryError> {
    let pin = match check_target(url).await {
        Target::Safe { pin } => pin,
        Target::Blocked(msg) => return Err(DeliveryError::terminal(msg)),
        Target::Unresolved(msg) => return Err(DeliveryError::retryable(msg)),
    };

    let bytes = serde_json::to_vec(body)
        .map_err(|e| DeliveryError::retryable(format!("序列化事件体失败: {e}")))?;
    // 不跟随重定向（I1）：check_target 只校验初始 URL，跟随 302/307 会绕过发送时
    // 对链路本地地址的封禁。3xx 一律按普通投递失败处理（进重试）。
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::none())
        // 不走环境变量代理：代理会让连接改由代理解析域名，绕过下面的 IP 钉定
        .no_proxy();
    if let Some((host, addr)) = pin {
        // 只覆盖 DNS 解析；URL 的 Host 头与 HTTPS SNI / 证书校验仍使用原域名
        builder = builder.resolve(&host, addr);
    }
    let client = builder
        .build()
        .map_err(|e| DeliveryError::retryable(format!("建 HTTP 客户端失败: {e}")))?;
    let mut req = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(bytes.clone());
    // 未配置密钥 = 不签（兼容旧接收方）；配了就签，时间戳与签名同一次生成
    if !secret.is_empty() {
        let ts = crate::util::now_unix();
        req = req
            .header(HEADER_TIMESTAMP, ts.to_string())
            .header(HEADER_SIGNATURE, sign(secret, ts, &bytes));
    }

    match req.send().await {
        Ok(r) if r.status().is_success() => Ok(()),
        Ok(r) => Err(DeliveryError::retryable(format!(
            "HTTP {}",
            r.status().as_u16()
        ))),
        Err(e) => Err(DeliveryError::retryable(format!("{e}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 已知向量（独立用 python hmac/hashlib 算的固定值）：secret-key,
    /// ts = 1700000000, body = `{"event":"notice.published"}`。
    #[test]
    fn signature_is_hmac_sha256_of_ts_dot_body() {
        assert_eq!(
            sign(
                "secret-key",
                1_700_000_000,
                br#"{"event":"notice.published"}"#
            ),
            "sha256=1e5c6eb66be401446bb836769daae2d22a1d2e73cfbfdff272fc7b7e2a159082"
        );
        assert_ne!(
            sign(
                "other-key",
                1_700_000_000,
                br#"{"event":"notice.published"}"#
            ),
            sign(
                "secret-key",
                1_700_000_000,
                br#"{"event":"notice.published"}"#
            )
        );
    }

    /// F4-4：解析结果判定是纯函数；任一命中即拦（含 IPv4-mapped 与链路本地）。
    #[test]
    fn any_resolved_blocked_address_rejects_the_whole_target() {
        use std::net::Ipv4Addr;
        let ok = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));
        let meta = "169.254.169.254".parse::<IpAddr>().unwrap();
        let zero = "0.0.0.0".parse::<IpAddr>().unwrap();
        let v6_link = "fe80::1".parse::<IpAddr>().unwrap();
        let mapped = "::ffff:169.254.169.254".parse::<IpAddr>().unwrap();
        let loopback = "127.0.0.1".parse::<IpAddr>().unwrap();
        let local = "192.168.1.2".parse::<IpAddr>().unwrap();

        assert_eq!(blocked_addr(vec![ok]), None);
        assert_eq!(blocked_addr(vec![ok, local, loopback]), None);
        for bad in [meta, zero, v6_link, mapped] {
            assert_eq!(blocked_addr(vec![ok, bad]), Some(bad), "{bad} 必须拦");
        }
    }

    /// 字面量路径不发 DNS：链路本地直接终态，回环直接放行（无需钉 IP）。
    #[tokio::test]
    async fn literal_hosts_are_checked_without_dns() {
        match check_target("http://169.254.169.254/latest/meta-data").await {
            Target::Blocked(msg) => assert!(msg.contains("链路本地"), "{msg}"),
            _ => panic!("链路本地字面量必须是终态拦截"),
        }
        assert!(matches!(
            check_target("http://127.0.0.1:9/hook").await,
            Target::Safe { pin: None }
        ));
        assert!(matches!(
            check_target("http://[::]/hook").await,
            Target::Blocked(_)
        ));
    }

    /// 域名解析结果：全部放行时钉到第一个地址（保留回环/私网放行策略）；
    /// 任一命中封禁即整目标拒绝；空结果按可重试失败。
    #[test]
    fn resolved_domain_pins_first_validated_ip() {
        let ok = "93.184.216.34".parse::<IpAddr>().unwrap();
        let loopback = "127.0.0.1".parse::<IpAddr>().unwrap();
        let local = "192.168.1.2".parse::<IpAddr>().unwrap();
        let meta = "169.254.169.254".parse::<IpAddr>().unwrap();

        let Target::Safe { pin } = pin_target("hooks.example", 8443, [ok, local]) else {
            panic!("全部放行应 Safe");
        };
        assert_eq!(
            pin,
            Some(("hooks.example".to_string(), SocketAddr::new(ok, 8443)))
        );

        // 保留既有策略：回环地址允许，且同样钉到已校验 IP
        let Target::Safe { pin } = pin_target("localhost", 80, [loopback]) else {
            panic!("回环应放行");
        };
        assert_eq!(
            pin,
            Some(("localhost".to_string(), SocketAddr::new(loopback, 80)))
        );

        // 任一解析结果命中封禁：整目标终态拒绝，不给部分钉定留口子
        assert!(matches!(
            pin_target("hooks.example", 443, [ok, meta]),
            Target::Blocked(_)
        ));
        assert!(matches!(
            pin_target("empty.example", 443, Vec::<IpAddr>::new()),
            Target::Unresolved(_)
        ));
    }
}
