//! mac/Linux 的 HTTPS GET：minreq + rustls，纯 Rust、无系统库。显式代理只认环境变量
//! （HTTPS_PROXY / https_proxy / ALL_PROXY / all_proxy，HTTP CONNECT）；没有就直连。
use std::io::Read;

fn proxy_from_env() -> Option<String> {
    ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty())
}

fn request(url: &str, timeout: u64) -> Option<minreq::ResponseLazy> {
    let mut request = minreq::get(url)
        .with_timeout(timeout)
        .with_follow_redirects(false)
        .with_max_headers_size(65536usize)
        .with_header("User-Agent", "MeowFollow-update");
    if let Some(proxy) = proxy_from_env() {
        request = request.with_proxy(minreq::Proxy::new(proxy.trim()).ok()?);
    }
    request.send_lazy().ok()
}

pub fn get(url: &str, limit: usize) -> Option<Vec<u8>> {
    let timeout = if limit > 65536 { 90 } else { 10 };
    let started = std::time::Instant::now();
    let mut response = request(url, timeout)?;
    if super::allow_redirects(url) {
        // minreq 自动跳转允许中途降到 HTTP。逐跳检查 GitHub 附件的 HTTPS 地址。
        for _ in 0..4 {
            if !matches!(response.status_code, 301 | 302 | 303 | 307 | 308) { break; }
            let next = response.headers.get("location")?;
            let remaining = timeout.checked_sub(started.elapsed().as_secs())?;
            if remaining == 0 || !next.starts_with("https://") { return None; }
            response = request(next, remaining)?;
        }
    }
    if response.status_code != 200 { return None; }
    let mut body = Vec::new();
    Read::take(response, limit as u64 + 1).read_to_end(&mut body).ok()?;
    (body.len() <= limit).then_some(body)
}

#[cfg(test)]
mod tests {
    #[test]
    fn proxy_env_vars_are_optional() {
        // 不设环境变量时直连；这里只保证不 panic、返回类型正确。
        assert!(super::proxy_from_env().map(|v| !v.trim().is_empty()).unwrap_or(true));
    }
}
