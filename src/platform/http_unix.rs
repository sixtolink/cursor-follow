//! mac/Linux 的 HTTPS GET：minreq + rustls，纯 Rust、无系统库。显式代理只认环境变量
//! （HTTPS_PROXY / https_proxy / ALL_PROXY / all_proxy，HTTP CONNECT）；没有就直连。5 秒超时，正文最多 1 MiB。
const LIMIT: usize = 1 << 20;
const TIMEOUT_SECS: u64 = 5;

fn proxy_from_env() -> Option<String> {
    ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty())
}

pub fn get(url: &str) -> Option<Vec<u8>> {
    let mut request = minreq::get(url)
        .with_timeout(TIMEOUT_SECS)
        .with_header("User-Agent", "MeowFollow-update")
        .with_header("Accept", "application/vnd.github+json");
    if let Some(proxy) = proxy_from_env() {
        request = request.with_proxy(minreq::Proxy::new(proxy.trim()).ok()?);
    }
    let response = request.send().ok()?;
    if response.status_code != 200 { return None; }
    let body = response.as_bytes();
    (body.len() <= LIMIT).then(|| body.to_vec())
}

#[cfg(test)]
mod tests {
    #[test]
    fn proxy_env_vars_are_optional() {
        // 不设环境变量时直连；这里只保证不 panic、返回类型正确。
        assert!(super::proxy_from_env().map(|v| !v.trim().is_empty()).unwrap_or(true));
    }
}