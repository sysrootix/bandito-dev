use crate::ApiError;
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Auth(IpAddr),
    Login(String),
    Feedback(IpAddr),
}

#[derive(Clone, Default)]
pub(crate) struct Limits(Arc<Mutex<Windows>>);

#[derive(Default)]
struct Windows {
    // Entries are expiration times in monotonic order.
    entries: HashMap<Key, VecDeque<Instant>>,
    next_gc: Option<Instant>,
}

impl Limits {
    pub fn login(&self, email: &str) -> Result<(), u64> {
        self.check(Key::Login(email.to_owned()))
    }

    fn check(&self, key: Key) -> Result<(), u64> {
        let (max, seconds) = match key {
            Key::Feedback(_) => (5, 600),
            _ => (10, 60),
        };
        let mut windows = self.0.lock().unwrap();
        let now = Instant::now();
        if windows.next_gc.is_none_or(|deadline| now >= deadline) {
            windows
                .entries
                .retain(|_, queue| queue.back().is_some_and(|end| *end > now));
            windows.next_gc = Some(now + Duration::from_secs(30));
        }
        if windows.entries.len() >= 65536 && !windows.entries.contains_key(&key) {
            return Err(30);
        }
        let queue = windows.entries.entry(key).or_default();
        while queue.front().is_some_and(|end| *end <= now) {
            queue.pop_front();
        }
        if queue.len() >= max {
            return Err((queue[0] - now).as_secs_f64().ceil() as u64);
        }
        queue.push_back(now + Duration::from_secs(seconds));
        Ok(())
    }
}

pub(crate) fn retry(seconds: u64) -> Response {
    let mut response = ApiError(StatusCode::TOO_MANY_REQUESTS, "rate_limited").into_response();
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, seconds.into());
    response
}

fn client_ip(req: &Request) -> IpAddr {
    let Some(ConnectInfo(peer)) = req.extensions().get::<ConnectInfo<SocketAddr>>() else {
        return std::net::Ipv4Addr::UNSPECIFIED.into();
    };
    // Only the loopback Caddy proxy is trusted. Ignore client-supplied prefixes.
    if peer.ip().is_loopback() {
        for name in ["x-forwarded-for", "x-real-ip"] {
            if let Some(ip) = req
                .headers()
                .get_all(name)
                .iter()
                .next_back()
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit(',').next())
                .and_then(|v| v.trim().parse::<IpAddr>().ok())
            {
                return ip.to_canonical();
            }
        }
    }
    peer.ip().to_canonical()
}

pub(crate) async fn guard(State(limits): State<Limits>, req: Request, next: Next) -> Response {
    let ip = client_ip(&req);
    let key = if req.uri().path().ends_with("/feedback") {
        Key::Feedback(ip)
    } else {
        Key::Auth(ip)
    };
    match limits.check(key) {
        Ok(()) => next.run(req).await,
        Err(seconds) => retry(seconds),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_headers_require_a_local_proxy() {
        let mut request = Request::new(axum::body::Body::empty());
        request
            .headers_mut()
            .insert("x-real-ip", "192.0.2.1".parse().unwrap());
        for (peer, expected) in [
            ("203.0.113.9:80", "203.0.113.9"),
            ("127.0.0.1:80", "192.0.2.1"),
        ] {
            request
                .extensions_mut()
                .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
            assert_eq!(client_ip(&request).to_string(), expected);
        }
    }
}
