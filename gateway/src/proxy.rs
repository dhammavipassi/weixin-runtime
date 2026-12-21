use anyhow::{Context, Result};
use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{HeaderName, HeaderValue, AUTHORIZATION, CONNECTION, HOST, UPGRADE};
use hyper::{Request, Response, StatusCode, Version};
use hyper_util::rt::TokioIo;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub type RespBody = BoxBody<Bytes, hyper::Error>;

pub fn full_body(data: impl Into<Bytes>) -> RespBody {
    Full::new(data.into())
        .map_err(|never| match never {})
        .boxed()
}

pub fn is_websocket_upgrade(req: &Request<Incoming>) -> bool {
    let has_upgrade = req
        .headers()
        .get(UPGRADE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false);
    let has_conn_upgrade = req
        .headers()
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| {
            v.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("upgrade"))
        });
    has_upgrade && has_conn_upgrade
}

/// Proxy a standard HTTP request or a WebSocket Upgrade tunnel to loopback Selkies.
pub async fn proxy_to_upstream(
    req: Request<Incoming>,
    upstream_addr: &str,
    peer_addr: SocketAddr,
    is_tls: bool,
) -> Response<RespBody> {
    if is_websocket_upgrade(&req) {
        return proxy_websocket_upgrade(req, upstream_addr, peer_addr, is_tls).await;
    }
    match proxy_http(req, upstream_addr, peer_addr, is_tls).await {
        Ok(resp) => resp,
        Err(err) => {
            eprintln!("[gateway] Upstream HTTP proxy error ({upstream_addr}): {err:#}");
            Response::builder()
                .status(StatusCode::BAD_GATEWAY)
                .header("content-type", "text/plain; charset=utf-8")
                .body(full_body(format!("Upstream desktop server unavailable: {err}")))
                .unwrap()
        }
    }
}

async fn proxy_http(
    mut req: Request<Incoming>,
    upstream_addr: &str,
    peer_addr: SocketAddr,
    is_tls: bool,
) -> Result<Response<RespBody>> {
    let stream = TcpStream::connect(upstream_addr)
        .await
        .with_context(|| format!("connect {upstream_addr}"))?;
    let io = TokioIo::new(stream);

    let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
        .await
        .context("upstream http1 handshake")?;
    tokio::spawn(async move {
        if let Err(err) = conn.await {
            eprintln!("[gateway] Upstream connection error: {err}");
        }
    });

    // Preserve Host, strip gateway Authorization and hop-by-hop headers, attach X-Forwarded-*.
    let orig_host = req.headers().get(HOST).cloned();
    strip_hop_by_hop_headers(req.headers_mut(), false);
    req.headers_mut().remove(AUTHORIZATION);
    if let Some(h) = orig_host {
        req.headers_mut()
            .entry(HeaderName::from_static("x-forwarded-host"))
            .or_insert(h.clone());
        req.headers_mut().insert(HOST, h);
    }
    add_forwarded_headers(req.headers_mut(), peer_addr, is_tls);
    *req.version_mut() = Version::HTTP_11;

    let resp = sender
        .send_request(req)
        .await
        .context("send request to upstream")?;
    let (mut parts, body) = resp.into_parts();
    strip_hop_by_hop_headers(&mut parts.headers, false);
    Ok(Response::from_parts(parts, body.boxed()))
}

async fn proxy_websocket_upgrade(
    mut req: Request<Incoming>,
    upstream_addr: &str,
    peer_addr: SocketAddr,
    is_tls: bool,
) -> Response<RespBody> {
    let mut upstream = match TcpStream::connect(upstream_addr).await {
        Ok(s) => s,
        Err(err) => {
            eprintln!("[gateway] Upstream WebSocket connect error ({upstream_addr}): {err}");
            return Response::builder()
                .status(StatusCode::BAD_GATEWAY)
                .header("content-type", "text/plain; charset=utf-8")
                .body(full_body(format!("Upstream desktop unavailable: {err}")))
                .unwrap();
        }
    };

    let orig_host = req.headers().get(HOST).cloned();
    strip_hop_by_hop_headers(req.headers_mut(), true);
    req.headers_mut().remove(AUTHORIZATION);
    if let Some(h) = orig_host {
        req.headers_mut()
            .entry(HeaderName::from_static("x-forwarded-host"))
            .or_insert(h.clone());
        req.headers_mut().insert(HOST, h);
    }
    add_forwarded_headers(req.headers_mut(), peer_addr, is_tls);

    // Serialize the raw HTTP/1.1 upgrade request to upstream.
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let mut raw_req = format!("{} {} HTTP/1.1\r\n", req.method(), path_and_query);
    for (name, value) in req.headers() {
        if let Ok(val_str) = value.to_str() {
            raw_req.push_str(&format!("{}: {}\r\n", name.as_str(), val_str));
        }
    }
    raw_req.push_str("\r\n");

    if let Err(err) = upstream.write_all(raw_req.as_bytes()).await {
        eprintln!("[gateway] Failed to write WebSocket upgrade request: {err}");
        return Response::builder()
            .status(StatusCode::BAD_GATEWAY)
            .body(full_body("Failed to forward WebSocket upgrade"))
            .unwrap();
    }

    // Read upstream HTTP response headers until \r\n\r\n.
    let mut resp_buf = Vec::with_capacity(4096);
    let mut header_end = None;
    let mut tmp = [0u8; 2048];
    while header_end.is_none() {
        let n = match upstream.read(&mut tmp).await {
            Ok(0) => {
                return Response::builder()
                    .status(StatusCode::BAD_GATEWAY)
                    .body(full_body("Upstream closed during WebSocket handshake"))
                    .unwrap();
            }
            Ok(n) => n,
            Err(err) => {
                return Response::builder()
                    .status(StatusCode::BAD_GATEWAY)
                    .body(full_body(format!("Upstream WebSocket read error: {err}")))
                    .unwrap();
            }
        };
        resp_buf.extend_from_slice(&tmp[..n]);
        if resp_buf.len() > 65536 {
            return Response::builder()
                .status(StatusCode::BAD_GATEWAY)
                .body(full_body("Upstream WebSocket response headers too large"))
                .unwrap();
        }
        if let Some(pos) = find_header_end(&resp_buf) {
            header_end = Some(pos);
        }
    }
    let header_end = header_end.unwrap();
    let header_bytes = &resp_buf[..header_end];
    let leftover = resp_buf[header_end + 4..].to_vec();

    let header_text = String::from_utf8_lossy(header_bytes);
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .and_then(|c| StatusCode::from_u16(c).ok())
        .unwrap_or(StatusCode::BAD_GATEWAY);

    let mut builder = Response::builder().status(status_code);
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.trim().as_bytes()),
                HeaderValue::from_str(v.trim()),
            ) {
                builder = builder.header(name, val);
            }
        }
    }

    if status_code != StatusCode::SWITCHING_PROTOCOLS {
        return builder.body(full_body(leftover)).unwrap();
    }

    // Spawn bidirectional tunnel once client upgrade completes.
    tokio::spawn(async move {
        match hyper::upgrade::on(req).await {
            Ok(upgraded) => {
                let mut client_io = TokioIo::new(upgraded);
                if !leftover.is_empty() {
                    if let Err(err) = client_io.write_all(&leftover).await {
                        eprintln!("[gateway] Failed to flush WebSocket leftover bytes: {err}");
                        return;
                    }
                }
                if let Err(err) = tokio::io::copy_bidirectional(&mut client_io, &mut upstream).await
                {
                    let kind = err.kind();
                    if !matches!(
                        kind,
                        std::io::ErrorKind::ConnectionReset
                            | std::io::ErrorKind::BrokenPipe
                            | std::io::ErrorKind::UnexpectedEof
                    ) {
                        eprintln!("[gateway] WebSocket tunnel error: {err}");
                    }
                }
            }
            Err(err) => {
                eprintln!("[gateway] Client WebSocket upgrade error: {err}");
            }
        }
    });

    builder.body(full_body(Bytes::new())).unwrap()
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn add_forwarded_headers(headers: &mut hyper::HeaderMap, peer_addr: SocketAddr, is_tls: bool) {
    let ip = peer_addr.ip().to_string();
    let xff_name = HeaderName::from_static("x-forwarded-for");
    let new_xff = match headers.get(&xff_name).and_then(|v| v.to_str().ok()) {
        Some(existing) if !existing.is_empty() => format!("{existing}, {ip}"),
        _ => ip,
    };
    if let Ok(val) = HeaderValue::from_str(&new_xff) {
        headers.insert(xff_name, val);
    }
    let proto_name = HeaderName::from_static("x-forwarded-proto");
    if !headers.contains_key(&proto_name) {
        headers.insert(
            proto_name,
            HeaderValue::from_static(if is_tls { "https" } else { "http" }),
        );
    }
}

fn strip_hop_by_hop_headers(headers: &mut hyper::HeaderMap, preserve_upgrade: bool) {
    let extra: Vec<HeaderName> = headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .filter(|s| !(preserve_upgrade && s.eq_ignore_ascii_case("upgrade")))
        .filter_map(|s| HeaderName::from_bytes(s.as_bytes()).ok())
        .collect();

    for name in extra {
        headers.remove(name);
    }

    for static_name in [
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailers",
        "transfer-encoding",
    ] {
        headers.remove(static_name);
    }

    if !preserve_upgrade {
        headers.remove(CONNECTION);
        headers.remove(UPGRADE);
    }
}
