//! IPv4-only DNS resolution for reqwest clients.
//!
//! The deployed core engine network has no IPv6 path. reqwest's default
//! `GaiResolver` asks for `AF_UNSPEC`, so every broker/gateway hostname also
//! emits an unanswered AAAA lookup. This resolver resolves hostnames with
//! `getaddrinfo(AF_INET)` and keeps explicit IPv6/IPv4 literals untouched.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Resolves hostnames to IPv4 addresses only; IP literals pass through.
#[derive(Debug, Default, Clone, Copy)]
pub struct Ipv4Resolver;

impl Resolve for Ipv4Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs = resolve_ipv4_only(&host).await?;
            let addrs: Addrs = Box::new(addrs.into_iter());
            Ok(addrs)
        })
    }
}

/// Resolve `host` without issuing AAAA lookups. Explicit IP literals are
/// returned as-is (port 0, replaced by reqwest with the scheme port).
pub async fn resolve_ipv4_only(host: &str) -> Result<Vec<SocketAddr>, BoxError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, 0)]);
    }
    let host = host.to_string();
    tokio::task::spawn_blocking(move || resolve_blocking(&host))
        .await
        .map_err(|error| Box::new(error) as BoxError)?
}

fn ipv4_hints() -> libc::addrinfo {
    let mut hints: libc::addrinfo = unsafe { std::mem::zeroed() };
    hints.ai_family = libc::AF_INET;
    hints.ai_socktype = libc::SOCK_STREAM;
    hints
}

fn keeps_ipv4(family: libc::c_int) -> bool {
    family == libc::AF_INET
}

fn resolve_blocking(host: &str) -> Result<Vec<SocketAddr>, BoxError> {
    let c_host = std::ffi::CString::new(host)?;
    let hints = ipv4_hints();
    let mut result: *mut libc::addrinfo = std::ptr::null_mut();
    let code = unsafe { libc::getaddrinfo(c_host.as_ptr(), std::ptr::null(), &hints, &mut result) };
    if code != 0 {
        if !result.is_null() {
            // freeaddrinfo must run on every exit path.
            unsafe { libc::freeaddrinfo(result) };
        }
        return Err(format!("getaddrinfo AF_INET failed: {code}").into());
    }

    let mut addrs = Vec::new();
    let mut current = result;
    while !current.is_null() {
        let entry = unsafe { &*current };
        if keeps_ipv4(entry.ai_family) && !entry.ai_addr.is_null() {
            let sockaddr = unsafe { &*(entry.ai_addr as *const libc::sockaddr_in) };
            let ip = std::net::Ipv4Addr::from(sockaddr.sin_addr.s_addr.to_ne_bytes());
            addrs.push(SocketAddr::new(IpAddr::V4(ip), 0));
        }
        current = unsafe { (*current).ai_next };
    }
    // Success, empty, and mismatched-entry paths all reach this free.
    unsafe { libc::freeaddrinfo(result) };

    if addrs.is_empty() {
        return Err(format!("no IPv4 address for {host}").into());
    }
    Ok(addrs)
}

/// reqwest client builder with the IPv4-only resolver installed.
pub fn ipv4_client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().dns_resolver(Arc::new(Ipv4Resolver))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn getaddrinfo_hints_request_ipv4_only() {
        let hints = ipv4_hints();
        assert_eq!(hints.ai_family, libc::AF_INET);
        assert_eq!(hints.ai_socktype, libc::SOCK_STREAM);
        assert!(!keeps_ipv4(libc::AF_INET6));
    }

    #[tokio::test]
    async fn literals_keep_their_family() {
        let v4 = resolve_ipv4_only("127.0.0.1").await.unwrap();
        assert_eq!(v4, vec![SocketAddr::new("127.0.0.1".parse().unwrap(), 0)]);

        let v6 = resolve_ipv4_only("::1").await.unwrap();
        assert_eq!(v6, vec![SocketAddr::new("::1".parse().unwrap(), 0)]);
    }

    #[tokio::test]
    async fn hostname_resolves_to_ipv4_only() {
        let addrs = resolve_ipv4_only("localhost").await.unwrap();
        assert!(!addrs.is_empty());
        assert!(addrs.iter().all(|addr| addr.is_ipv4()));
        assert!(addrs.iter().all(|addr| matches!(addr.ip(), IpAddr::V4(_))));
    }

    #[tokio::test]
    async fn ipv4_client_reaches_loopback() {
        use axum::{routing::get, Router};

        let app = Router::new().route("/", get(|| async { "ok" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let body = ipv4_client_builder()
            .build()
            .expect("ipv4 reqwest client")
            .get(format!("{base}/"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(body, "ok");
        server.abort();
    }
}
