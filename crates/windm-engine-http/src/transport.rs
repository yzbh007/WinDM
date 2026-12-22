use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, Uri};
use http_body_util::Empty;
use hyper::body::Incoming;
use hyper::client::conn::http2;
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::Url;
use windm_core::ProxyMode;

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
    pub bypass: Vec<String>,
}

impl ProxyConfig {
    pub fn from_settings(mode: ProxyMode, host: &str, port: &str, user: &str, pass: &str) -> Self {
        Self {
            mode,
            host: host.trim().to_string(),
            port: port.trim().parse().unwrap_or(7890),
            user: user.to_string(),
            pass: pass.to_string(),
            bypass: Vec::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.mode, ProxyMode::Http | ProxyMode::Socks5) && !self.host.is_empty()
    }

    pub fn should_bypass(&self, host: &str) -> bool {
        if self.bypass.is_empty() {
            return false;
        }
        let h = host.trim().to_ascii_lowercase();
        for rule in &self.bypass {
            if rule == "<local>" {
                if !h.contains('.') || h == "localhost" {
                    return true;
                }
                continue;
            }
            // Strip optional scheme (`http://`) and port (`:8080`) from rule pattern
            let r = rule
                .strip_prefix("http://")
                .or_else(|| rule.strip_prefix("https://"))
                .unwrap_or(rule);
            let r = r.split(':').next().unwrap_or(r);
            if !r.is_empty() && wildcard_match(r, &h) {
                return true;
            }
        }
        false
    }

    fn pool_key(&self) -> String {
        if !self.is_active() {
            return String::new();
        }
        format!("{:?}:{}:{}", self.mode, self.host.to_ascii_lowercase(), self.port)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct H2PoolKey {
    host: String,
    port: u16,
    proxy: String,
    slot: usize,
}

#[derive(Clone)]
struct CachedH2 {
    sender: http2::SendRequest<Empty<Bytes>>,
    peer_addr: String,
    tcp_rtt_ms: u64,
}

fn h2_pool() -> &'static Mutex<HashMap<H2PoolKey, CachedH2>> {
    static POOL: OnceLock<Mutex<HashMap<H2PoolKey, CachedH2>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

const RESPONSE_HEADER_TIMEOUT: Duration = Duration::from_secs(30);

#[allow(deprecated)]
pub fn shared_tls_config(alpn: &[&[u8]]) -> Arc<rustls::ClientConfig> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    let mut cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("valid TLS protocol versions")
        .with_root_certificates(root_store)
        .with_no_client_auth();
    cfg.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
    Arc::new(cfg)
}

fn default_h2_tls_config() -> Arc<rustls::ClientConfig> {
    static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    Arc::clone(CFG.get_or_init(|| shared_tls_config(&[b"h2", b"http/1.1"])))
}

fn default_h3_tls_config() -> Arc<rustls::ClientConfig> {
    static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    Arc::clone(CFG.get_or_init(|| shared_tls_config(&[b"h3"])))
}

pub fn basic_auth_header(user: &str, pass: &str) -> HeaderValue {
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
    HeaderValue::from_str(&format!("Basic {token}")).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// Real async TCP/Proxy connectivity probe returning round-trip latency in milliseconds.
pub async fn test_proxy_connectivity(proxy: &ProxyConfig) -> Result<u64, String> {
    let host = if proxy.host.is_empty() {
        "127.0.0.1"
    } else {
        &proxy.host
    };
    let addr = format!("{host}:{}", proxy.port);
    let start = Instant::now();
    let stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("Connection timed out ({addr})"))?
        .map_err(|e| format!("Connection failed ({addr}): {e}"))?;

    if proxy.mode == ProxyMode::Socks5 {
        let mut s = stream;
        let greeting: &[u8] = if proxy.user.is_empty() {
            &[0x05, 0x01, 0x00]
        } else {
            &[0x05, 0x02, 0x00, 0x02]
        };
        s.write_all(greeting)
            .await
            .map_err(|e| format!("SOCKS5 handshake failed: {e}"))?;
        let mut resp = [0u8; 2];
        s.read_exact(&mut resp)
            .await
            .map_err(|e| format!("SOCKS5 response failed: {e}"))?;
        if resp[0] != 0x05 {
            return Err("Target port is not a valid SOCKS5 proxy".to_string());
        }
    }

    Ok(start.elapsed().as_millis().max(1) as u64)
}

async fn connect_tcp(host: &str, port: u16, proxy: &ProxyConfig) -> Result<(TcpStream, String, u64), String> {
    let bypassed = proxy.should_bypass(host);
    if !bypassed && proxy.mode == ProxyMode::Socks5 && !proxy.host.is_empty() {
        let proxy_addr = format!("{}:{}", proxy.host, proxy.port);
        let mut s = tokio::time::timeout(Duration::from_secs(12), TcpStream::connect(&proxy_addr))
            .await
            .map_err(|_| "SOCKS5 proxy connection timed out".to_string())?
            .map_err(|e| format!("SOCKS5 proxy connection failed: {e}"))?;
        let _ = s.set_nodelay(true);
        let rtt_start = Instant::now();
        socks5_handshake(&mut s, host, port, &proxy.user, &proxy.pass).await?;
        let tcp_rtt_ms = rtt_start.elapsed().as_millis().max(1) as u64;
        let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_else(|_| proxy_addr);
        return Ok((s, peer, tcp_rtt_ms));
    }

    if !bypassed && proxy.mode == ProxyMode::Http && !proxy.host.is_empty() {
        let proxy_addr = format!("{}:{}", proxy.host, proxy.port);
        let mut s = tokio::time::timeout(Duration::from_secs(12), TcpStream::connect(&proxy_addr))
            .await
            .map_err(|_| "HTTP proxy connection timed out".to_string())?
            .map_err(|e| format!("HTTP proxy connection failed: {e}"))?;
        let _ = s.set_nodelay(true);
        let rtt_start = Instant::now();
        http_connect_tunnel(&mut s, host, port, &proxy.user, &proxy.pass).await?;
        let tcp_rtt_ms = rtt_start.elapsed().as_millis().max(1) as u64;
        let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_else(|_| proxy_addr);
        return Ok((s, peer, tcp_rtt_ms));
    }

    let addrs: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(10), tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| format!("DNS lookup timed out ({host}:{port})"))?
        .map_err(|e| format!("DNS lookup failed ({host}:{port}): {e}"))?
        .collect();
    let target_addr = addrs
        .into_iter()
        .next()
        .ok_or_else(|| format!("DNS returned no addresses ({host}:{port})"))?;
    let rtt_start = Instant::now();
    let s = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(target_addr))
        .await
        .map_err(|_| format!("Connection timed out ({target_addr})"))?
        .map_err(|e| format!("TCP connection failed ({target_addr}): {e}"))?;
    let tcp_rtt_ms = rtt_start.elapsed().as_millis().max(1) as u64;
    let _ = s.set_nodelay(true);
    let peer = s
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| target_addr.to_string());
    Ok((s, peer, tcp_rtt_ms))
}

async fn http_connect_tunnel(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    user: &str,
    pass: &str,
) -> Result<(), String> {
    let mut req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n");
    if !user.is_empty() {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| format!("HTTP CONNECT send failed: {e}"))?;

    let mut buf = Vec::with_capacity(512);
    let mut tmp = [0u8; 256];
    loop {
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|e| format!("HTTP CONNECT read failed: {e}"))?;
        if n == 0 {
            return Err("HTTP proxy closed connection prematurely".to_string());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 8192 {
            break;
        }
    }
    let header_str = String::from_utf8_lossy(&buf);
    if !header_str.starts_with("HTTP/1.1 200") && !header_str.starts_with("HTTP/1.0 200") {
        let first_line = header_str.lines().next().unwrap_or("Unknown error");
        return Err(format!("HTTP proxy rejected tunnel: {first_line}"));
    }
    Ok(())
}

async fn socks5_handshake(stream: &mut TcpStream, host: &str, port: u16, user: &str, pass: &str) -> Result<(), String> {
    let use_auth = !user.is_empty();
    let methods: &[u8] = if use_auth {
        &[0x05, 0x02, 0x00, 0x02]
    } else {
        &[0x05, 0x01, 0x00]
    };
    stream.write_all(methods).await.map_err(|e| e.to_string())?;
    let mut resp = [0u8; 2];
    stream.read_exact(&mut resp).await.map_err(|e| e.to_string())?;
    if resp[0] != 0x05 {
        return Err("Invalid SOCKS5 version response".to_string());
    }
    if resp[1] == 0x02 {
        let mut auth = Vec::with_capacity(3 + user.len() + pass.len());
        auth.push(0x01);
        auth.push(user.len().min(255) as u8);
        auth.extend_from_slice(&user.as_bytes()[..user.len().min(255)]);
        auth.push(pass.len().min(255) as u8);
        auth.extend_from_slice(&pass.as_bytes()[..pass.len().min(255)]);
        stream.write_all(&auth).await.map_err(|e| e.to_string())?;
        let mut aresp = [0u8; 2];
        stream.read_exact(&mut aresp).await.map_err(|e| e.to_string())?;
        if aresp[1] != 0x00 {
            return Err("SOCKS5 proxy authentication failed".to_string());
        }
    } else if resp[1] != 0x00 {
        return Err("Unsupported SOCKS5 authentication method".to_string());
    }

    let mut req = Vec::with_capacity(7 + host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host.len().min(255) as u8]);
    req.extend_from_slice(&host.as_bytes()[..host.len().min(255)]);
    req.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&req).await.map_err(|e| e.to_string())?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await.map_err(|e| e.to_string())?;
    if head[1] != 0x00 {
        return Err(format!("SOCKS5 target connection failed (code {})", head[1]));
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await.map_err(|e| e.to_string())?;
            let mut skip = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    Ok(())
}

pub struct OpenedResponse {
    pub response: Response<Incoming>,
    pub proto_label: &'static str,
    pub peer_addr: String,
    pub final_url: String,
    pub tcp_rtt_ms: u64,
}

/// Send an HTTP/1.1 or HTTP/2 request via `hyper` + `tokio-rustls`, following up to 10 redirects.
pub async fn send_hyper_request(
    initial_url: &str,
    method: Method,
    extra_headers: &HeaderMap,
    proxy: &ProxyConfig,
) -> Result<OpenedResponse, String> {
    send_hyper_request_with_slot(initial_url, method, extra_headers, proxy, 0).await
}

/// Same as `send_hyper_request`, sharding the HTTP/2 connection pool by `slot` so
/// parallel download workers keep independent TCP congestion windows while still
/// reusing their own connection across retries and work-stealing requests.
pub async fn send_hyper_request_with_slot(
    initial_url: &str,
    method: Method,
    extra_headers: &HeaderMap,
    proxy: &ProxyConfig,
    slot: usize,
) -> Result<OpenedResponse, String> {
    let mut current_url = initial_url.to_string();
    let mut current_method = method;
    let mut headers = extra_headers.clone();

    for _hop in 0..10 {
        let parsed = Url::parse(&current_url).map_err(|e| format!("Invalid URL: {e}"))?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        let is_https = scheme == "https";
        let host = parsed
            .host_str()
            .ok_or_else(|| "URL missing host".to_string())?
            .to_string();
        let port = parsed
            .port_or_known_default()
            .unwrap_or(if is_https { 443 } else { 80 });

        let path_and_query = match parsed.query() {
            Some(q) => format!("{}?{q}", parsed.path()),
            None => parsed.path().to_string(),
        };
        let uri: Uri = path_and_query
            .parse()
            .map_err(|e| format!("Invalid request path: {e}"))?;

        let host_header = if parsed.port().is_some() {
            format!("{host}:{port}")
        } else {
            host.clone()
        };

        let build_req = || -> Result<Request<Empty<Bytes>>, String> {
            let mut req_builder = Request::builder()
                .method(current_method.clone())
                .uri(uri.clone())
                .header(http::header::HOST, &host_header)
                .header(http::header::USER_AGENT, "WinDM/0.1 (Windows NT 10.0; x64)")
                .header(http::header::ACCEPT, "*/*");
            for (k, v) in &headers {
                req_builder = req_builder.header(k, v);
            }
            req_builder
                .body(Empty::<Bytes>::new())
                .map_err(|e| format!("Failed to build request: {e}"))
        };

        let effective_proxy_key = if proxy.should_bypass(&host) {
            String::new()
        } else {
            proxy.pool_key()
        };
        let pool_key = H2PoolKey {
            host: host.to_ascii_lowercase(),
            port,
            proxy: effective_proxy_key,
            slot,
        };

        // Fast path: reuse cached multiplexed HTTP/2 connection (P-01)
        let (resp, proto_label, peer_addr, tcp_rtt_ms) = if is_https {
            let cached = h2_pool().lock().ok().and_then(|mut map| {
                let entry = map.get(&pool_key)?.clone();
                if entry.sender.is_closed() {
                    map.remove(&pool_key);
                    None
                } else {
                    Some(entry)
                }
            });

            let mut reused_resp = None;
            if let Some(mut entry) = cached {
                let req = build_req()?;
                match tokio::time::timeout(RESPONSE_HEADER_TIMEOUT, entry.sender.send_request(req)).await {
                    Ok(Ok(r)) => {
                        reused_resp = Some((r, "HTTP/2", entry.peer_addr, entry.tcp_rtt_ms));
                    }
                    Ok(Err(_)) | Err(_) => {
                        if let Ok(mut map) = h2_pool().lock() {
                            map.remove(&pool_key);
                        }
                    }
                }
            }

            if let Some(hit) = reused_resp {
                hit
            } else {
                let req = build_req()?;
                let (tcp, peer_addr, tcp_rtt_ms) = connect_tcp(&host, port, proxy).await?;
                let connector = TlsConnector::from(default_h2_tls_config());
                let server_name =
                    ServerName::try_from(host.clone()).map_err(|_| format!("Invalid TLS host: {host}"))?;
                let buffered_tcp = tokio::io::BufReader::with_capacity(256 * 1024, tcp);
                let tls_stream =
                    tokio::time::timeout(Duration::from_secs(15), connector.connect(server_name, buffered_tcp))
                        .await
                        .map_err(|_| "TLS handshake timed out".to_string())?
                        .map_err(|e| format!("TLS handshake failed: {e}"))?;

                let negotiated_h2 = tls_stream.get_ref().1.alpn_protocol().is_some_and(|p| p == b"h2");

                if negotiated_h2 {
                    let io = TokioIo::new(tls_stream);
                    let (mut sender, conn) = http2::Builder::new(TokioExecutor::new())
                        .initial_stream_window_size(4 * 1024 * 1024)
                        .initial_connection_window_size(16 * 1024 * 1024)
                        .handshake(io)
                        .await
                        .map_err(|e| format!("HTTP/2 handshake failed: {e}"))?;
                    let cleanup_key = pool_key.clone();
                    tokio::spawn(async move {
                        let _ = conn.await;
                        if let Ok(mut map) = h2_pool().lock()
                            && map.get(&cleanup_key).is_some_and(|c| c.sender.is_closed())
                        {
                            map.remove(&cleanup_key);
                        }
                    });
                    if let Ok(mut map) = h2_pool().lock() {
                        map.insert(
                            pool_key.clone(),
                            CachedH2 {
                                sender: sender.clone(),
                                peer_addr: peer_addr.clone(),
                                tcp_rtt_ms,
                            },
                        );
                    }
                    let resp = tokio::time::timeout(RESPONSE_HEADER_TIMEOUT, sender.send_request(req))
                        .await
                        .map_err(|_| "HTTP/2 response headers timed out".to_string())?
                        .map_err(|e| format!("HTTP/2 request failed: {e}"))?;
                    (resp, "HTTP/2", peer_addr, tcp_rtt_ms)
                } else {
                    let io = TokioIo::new(tls_stream);
                    let (mut sender, conn) = hyper::client::conn::http1::Builder::new()
                        .max_buf_size(1024 * 1024)
                        .handshake(io)
                        .await
                        .map_err(|e| format!("HTTP/1.1 handshake failed: {e}"))?;
                    tokio::spawn(async move {
                        let _ = conn.await;
                    });
                    let resp = tokio::time::timeout(RESPONSE_HEADER_TIMEOUT, sender.send_request(req))
                        .await
                        .map_err(|_| "HTTP/1.1 response headers timed out".to_string())?
                        .map_err(|e| format!("HTTP/1.1 request failed: {e}"))?;
                    (resp, "HTTP/1.1", peer_addr, tcp_rtt_ms)
                }
            }
        } else {
            let req = build_req()?;
            let (tcp, peer_addr, tcp_rtt_ms) = connect_tcp(&host, port, proxy).await?;
            let io = TokioIo::new(tcp);
            let (mut sender, conn) = hyper::client::conn::http1::Builder::new()
                .max_buf_size(1024 * 1024)
                .handshake(io)
                .await
                .map_err(|e| format!("HTTP/1.1 handshake failed: {e}"))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            let resp = tokio::time::timeout(RESPONSE_HEADER_TIMEOUT, sender.send_request(req))
                .await
                .map_err(|_| "HTTP/1.1 response headers timed out".to_string())?
                .map_err(|e| format!("HTTP/1.1 request failed: {e}"))?;
            (resp, "HTTP/1.1", peer_addr, tcp_rtt_ms)
        };

        let status = resp.status();
        if matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) && let Some(loc) = resp.headers().get(http::header::LOCATION).and_then(|v| v.to_str().ok())
        {
            let next_url = parsed
                .join(loc)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| loc.to_string());
            let same_origin = Url::parse(&next_url).ok().is_some_and(|next| {
                let next_scheme = next.scheme().to_ascii_lowercase();
                let next_is_https = next_scheme == "https";
                let next_host = next.host_str().unwrap_or("");
                let next_port = next
                    .port_or_known_default()
                    .unwrap_or(if next_is_https { 443 } else { 80 });
                next_scheme == scheme && next_host.eq_ignore_ascii_case(&host) && next_port == port
            });
            // Strip sensitive headers on cross-origin redirect (S-01)
            if !same_origin {
                headers.remove(http::header::AUTHORIZATION);
                headers.remove(http::header::COOKIE);
                headers.remove(http::header::PROXY_AUTHORIZATION);
            }
            if status == StatusCode::SEE_OTHER && current_method != Method::HEAD {
                current_method = Method::GET;
            }
            current_url = next_url;
            continue;
        }

        return Ok(OpenedResponse {
            response: resp,
            proto_label,
            peer_addr,
            final_url: current_url,
            tcp_rtt_ms,
        });
    }

    Err("Too many redirects (>10)".to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct H3PoolKey {
    host: String,
    port: u16,
    slot: usize,
}

#[derive(Clone)]
struct CachedH3 {
    send_req: h3::client::SendRequest<h3_quinn::OpenStreams, Bytes>,
    peer_addr: String,
    alive: Arc<std::sync::atomic::AtomicBool>,
}

fn h3_pool() -> &'static Mutex<HashMap<H3PoolKey, CachedH3>> {
    static POOL: OnceLock<Mutex<HashMap<H3PoolKey, CachedH3>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct OpenedH3Response {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub peer_addr: String,
    pub stream: h3::client::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>,
}

async fn get_or_connect_h3(url_str: &str, slot: usize) -> Result<CachedH3, String> {
    let parsed = Url::parse(url_str).map_err(|e| format!("Invalid URL: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("HTTP/3 requires https".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL missing host".to_string())?
        .to_string();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let key = H3PoolKey {
        host: host.to_ascii_lowercase(),
        port,
        slot,
    };

    if let Ok(mut map) = h3_pool().lock()
        && let Some(entry) = map.get(&key)
    {
        if entry.alive.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(entry.clone());
        }
        map.remove(&key);
    }

    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("DNS lookup failed: {e}"))?
        .collect();
    let target = addrs
        .into_iter()
        .find(|a| a.is_ipv4())
        .ok_or_else(|| "No IPv4 address for HTTP/3".to_string())?;

    let mut endpoint =
        quinn::Endpoint::client("0.0.0.0:0".parse().expect("valid bind addr")).map_err(|e| e.to_string())?;
    let quic_crypto =
        quinn::crypto::rustls::QuicClientConfig::try_from(default_h3_tls_config()).map_err(|e| e.to_string())?;
    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(quic_crypto)));

    let conn = tokio::time::timeout(
        Duration::from_secs(3),
        endpoint.connect(target, &host).map_err(|e| e.to_string())?,
    )
    .await
    .map_err(|_| "QUIC handshake timed out".to_string())?
    .map_err(|e| format!("QUIC handshake failed: {e}"))?;

    let peer_addr = conn.remote_address().to_string();
    let (mut driver, send_req) = h3::client::new(h3_quinn::Connection::new(conn))
        .await
        .map_err(|e| format!("HTTP/3 init failed: {e}"))?;

    let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let alive_bg = Arc::clone(&alive);
    let cleanup_key = key.clone();
    tokio::spawn(async move {
        let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
        alive_bg.store(false, std::sync::atomic::Ordering::Release);
        // Keep `endpoint` alive until the driver closes
        drop(endpoint);
        if let Ok(mut map) = h3_pool().lock()
            && map
                .get(&cleanup_key)
                .is_some_and(|c| !c.alive.load(std::sync::atomic::Ordering::Acquire))
        {
            map.remove(&cleanup_key);
        }
    });

    let entry = CachedH3 {
        send_req,
        peer_addr,
        alive,
    };
    if let Ok(mut map) = h3_pool().lock() {
        map.insert(key, entry.clone());
    }
    Ok(entry)
}

/// Probe HTTP/3 (QUIC) availability and warm slot 0 in the H3 pool.
pub async fn try_http3_probe(url_str: &str) -> Option<String> {
    let entry = get_or_connect_h3(url_str, 0).await.ok()?;
    Some(entry.peer_addr)
}

/// Send an HTTP/3 request over QUIC (`quinn` + `h3`), reusing the sharded connection pool.
/// Redirects (3xx) return `Err` so callers seamlessly fall back to `send_hyper_request_with_slot`.
pub async fn send_h3_request_with_slot(
    url_str: &str,
    method: Method,
    extra_headers: &HeaderMap,
    slot: usize,
) -> Result<OpenedH3Response, String> {
    let uri: Uri = url_str.parse().map_err(|e| format!("Invalid H3 URI: {e}"))?;
    let mut entry = get_or_connect_h3(url_str, slot).await?;

    let mut req_builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(http::header::USER_AGENT, "WinDM/0.1 (Windows NT 10.0; x64)")
        .header(http::header::ACCEPT, "*/*");
    for (k, v) in extra_headers {
        req_builder = req_builder.header(k, v);
    }
    let req = req_builder
        .body(())
        .map_err(|e| format!("Failed to build H3 request: {e}"))?;

    let mut stream = tokio::time::timeout(RESPONSE_HEADER_TIMEOUT, entry.send_req.send_request(req))
        .await
        .map_err(|_| {
            entry.alive.store(false, std::sync::atomic::Ordering::Release);
            "HTTP/3 send_request timed out".to_string()
        })?
        .map_err(|e| {
            entry.alive.store(false, std::sync::atomic::Ordering::Release);
            format!("HTTP/3 send_request failed: {e}")
        })?;
    stream.finish().await.map_err(|e| {
        entry.alive.store(false, std::sync::atomic::Ordering::Release);
        format!("HTTP/3 finish failed: {e}")
    })?;

    let resp = tokio::time::timeout(RESPONSE_HEADER_TIMEOUT, stream.recv_response())
        .await
        .map_err(|_| {
            entry.alive.store(false, std::sync::atomic::Ordering::Release);
            "HTTP/3 response headers timed out".to_string()
        })?
        .map_err(|e| {
            entry.alive.store(false, std::sync::atomic::Ordering::Release);
            format!("HTTP/3 recv_response failed: {e}")
        })?;

    let status = resp.status();
    if status.is_redirection() {
        return Err("HTTP/3 redirect fallback to hyper".to_string());
    }

    Ok(OpenedH3Response {
        status,
        headers: resp.headers().clone(),
        peer_addr: entry.peer_addr,
        stream,
    })
}

#[derive(Debug, Clone)]
pub struct UrlProbeInfo {
    pub total_bytes: Option<u64>,
    pub latency_ms: u64,
    pub server_ip: Option<std::net::IpAddr>,
    pub status_code: u16,
    pub is_torrent: bool,
    pub suggested_filename: Option<String>,
}

/// Match ASCII glob pattern supporting `*` anywhere (e.g. `192.168.*.*`, `*.lan`).
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn parse_content_range_total(val: &str) -> Option<u64> {
    let (_, total_part) = val.split_once('/')?;
    let trimmed = total_part.trim();
    if trimmed == "*" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

/// Probe an HTTP/HTTPS URL for file size, server IP, and round-trip connection latency.
pub async fn probe_http_url(
    url: &str,
    proxy: &ProxyConfig,
    use_auth: bool,
    auth_user: &str,
    auth_pass: &str,
) -> Result<UrlProbeInfo, String> {
    let mut headers = HeaderMap::new();
    if use_auth && (!auth_user.is_empty() || !auth_pass.is_empty()) {
        headers.insert(http::header::AUTHORIZATION, basic_auth_header(auth_user, auth_pass));
    }

    let head_res = tokio::time::timeout(
        Duration::from_secs(6),
        send_hyper_request(url, Method::HEAD, &headers, proxy),
    )
    .await
    .map_err(|_| "Probe timed out".to_string())?;

    let mut opened = match head_res {
        Ok(resp) => resp,
        Err(e) => return Err(e),
    };
    let mut latency_ms = opened.tcp_rtt_ms;

    let mut total_bytes = opened
        .response
        .headers()
        .get(http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());

    let head_status = opened.response.status();
    if total_bytes.is_none()
        || head_status == StatusCode::METHOD_NOT_ALLOWED
        || head_status == StatusCode::NOT_IMPLEMENTED
    {
        let mut range_headers = headers.clone();
        range_headers.insert(http::header::RANGE, HeaderValue::from_static("bytes=0-0"));
        if let Ok(Ok(range_opened)) = tokio::time::timeout(
            Duration::from_secs(6),
            send_hyper_request(url, Method::GET, &range_headers, proxy),
        )
        .await
        {
            latency_ms = range_opened.tcp_rtt_ms;
            let r_status = range_opened.response.status();
            let parsed_total = range_opened
                .response
                .headers()
                .get(http::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range_total)
                .or_else(|| {
                    if r_status == StatusCode::OK {
                        range_opened
                            .response
                            .headers()
                            .get(http::header::CONTENT_LENGTH)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.trim().parse::<u64>().ok())
                    } else {
                        None
                    }
                });
            if parsed_total.is_some() {
                total_bytes = parsed_total;
            }
            opened = range_opened;
        }
    }

    let final_status = opened.response.status();
    if !final_status.is_success() {
        let reason = final_status.canonical_reason().unwrap_or("");
        return Err(format!("HTTP {} {reason}", final_status.as_u16()).trim().to_string());
    }

    // Avoid local DNS lookup when routing through a proxy to prevent DNS leaks (S-04).
    let server_ip = if !proxy.is_active()
        || Url::parse(&opened.final_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| proxy.should_bypass(h)))
            .unwrap_or(false)
    {
        opened
            .peer_addr
            .parse::<SocketAddr>()
            .ok()
            .map(|a| a.ip())
            .or_else(|| opened.peer_addr.parse::<std::net::IpAddr>().ok())
    } else {
        None
    };

    let content_type = opened
        .response
        .headers()
        .get(http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let content_disp_raw = opened
        .response
        .headers()
        .get(http::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let content_disp = content_disp_raw.to_ascii_lowercase();
    let suggested_filename = windm_core::parse_content_disposition_filename(content_disp_raw);
    let final_path = opened
        .final_url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_torrent = content_type.contains("application/x-bittorrent")
        || content_disp.contains(".torrent")
        || final_path.ends_with(".torrent");

    Ok(UrlProbeInfo {
        total_bytes,
        latency_ms,
        server_ip,
        status_code: opened.response.status().as_u16(),
        is_torrent,
        suggested_filename,
    })
}

/// Download a small HTTP/HTTPS payload (such as a `.torrent` file) using WinDM's proxy & auth settings.
pub async fn fetch_http_bytes(
    url: &str,
    proxy: &ProxyConfig,
    use_auth: bool,
    auth_user: &str,
    auth_pass: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    use http_body_util::BodyExt;

    let mut headers = HeaderMap::new();
    if use_auth && (!auth_user.is_empty() || !auth_pass.is_empty()) {
        headers.insert(http::header::AUTHORIZATION, basic_auth_header(auth_user, auth_pass));
    }

    let opened = tokio::time::timeout(
        Duration::from_secs(15),
        send_hyper_request(url, Method::GET, &headers, proxy),
    )
    .await
    .map_err(|_| "Torrent download timed out".to_string())??;

    let status = opened.response.status();
    if !status.is_success() {
        let reason = status.canonical_reason().unwrap_or("");
        return Err(format!("HTTP {} {reason}", status.as_u16()).trim().to_string());
    }

    let mut body = opened.response.into_body();
    let mut out = Vec::new();
    let read_res = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(frame_res) = body.frame().await {
            let frame = frame_res.map_err(|e| format!("Body read error: {e}"))?;
            if let Some(chunk) = frame.data_ref() {
                if out.len().saturating_add(chunk.len()) > max_bytes {
                    return Err(format!(
                        "Torrent payload exceeds {} MB limit",
                        max_bytes / (1024 * 1024)
                    ));
                }
                out.extend_from_slice(chunk);
            }
        }
        Ok::<(), String>(())
    })
    .await;

    match read_res {
        Ok(Ok(())) => Ok(out),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("Torrent download timed out".to_string()),
    }
}

/// Fetch raw bytes over HTTP/HTTPS with caller-provided headers (reuses TLS, redirects, and proxy config).
pub async fn fetch_http_bytes_with_headers(
    url: &str,
    headers: &HeaderMap,
    proxy: &ProxyConfig,
    max_bytes: usize,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    use http_body_util::BodyExt;

    let opened = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        send_hyper_request(url, Method::GET, headers, proxy),
    )
    .await
    .map_err(|_| "HTTP request timed out".to_string())??;

    let status = opened.response.status().as_u16();
    let mut body = opened.response.into_body();
    let mut out = Vec::new();
    let read_res = tokio::time::timeout(Duration::from_secs(timeout_secs), async {
        while let Some(frame_res) = body.frame().await {
            let frame = frame_res.map_err(|e| format!("Body read error: {e}"))?;
            if let Some(chunk) = frame.data_ref() {
                if out.len().saturating_add(chunk.len()) > max_bytes {
                    return Err(format!("Response exceeds {} bytes limit", max_bytes));
                }
                out.extend_from_slice(chunk);
            }
        }
        Ok::<(), String>(())
    })
    .await;

    match read_res {
        Ok(Ok(())) => Ok((status, out)),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("HTTP body read timed out".to_string()),
    }
}

/// Stream an HTTP/HTTPS GET response directly to `dest_path`, invoking `on_progress(received, total)`.
pub async fn download_http_to_file_with_progress(
    url: &str,
    headers: &HeaderMap,
    proxy: &ProxyConfig,
    dest_path: &std::path::Path,
    mut on_progress: impl FnMut(u64, Option<u64>) + Send,
) -> Result<u64, String> {
    use http_body_util::BodyExt;
    use tokio::io::AsyncWriteExt;

    let opened = tokio::time::timeout(
        Duration::from_secs(30),
        send_hyper_request(url, Method::GET, headers, proxy),
    )
    .await
    .map_err(|_| "Download connection timed out".to_string())??;

    let status = opened.response.status();
    if !status.is_success() {
        let reason = status.canonical_reason().unwrap_or("");
        return Err(format!("HTTP {} {reason}", status.as_u16()).trim().to_string());
    }

    let total = opened
        .response
        .headers()
        .get(http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    if let Some(parent) = dest_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }

    let mut file = tokio::fs::File::create(dest_path)
        .await
        .map_err(|e| format!("Failed to create file {}: {e}", dest_path.display()))?;

    let mut body = opened.response.into_body();
    let mut received = 0u64;
    on_progress(0, total);

    while let Some(frame_res) = tokio::time::timeout(Duration::from_secs(60), body.frame())
        .await
        .map_err(|_| "Download stalled (timed out)".to_string())?
    {
        let frame = frame_res.map_err(|e| format!("Download read error: {e}"))?;
        if let Some(chunk) = frame.data_ref() {
            file.write_all(chunk)
                .await
                .map_err(|e| format!("Failed to write file: {e}"))?;
            received = received.saturating_add(chunk.len() as u64);
            on_progress(received, total);
        }
    }

    file.flush().await.map_err(|e| format!("Failed to flush file: {e}"))?;
    Ok(received)
}

#[cfg(test)]
mod wildcard_tests {
    use super::*;

    #[test]
    fn proxy_bypass_supports_middle_wildcards() {
        let proxy = ProxyConfig {
            mode: ProxyMode::Http,
            host: "127.0.0.1".into(),
            port: 7890,
            user: String::new(),
            pass: String::new(),
            bypass: vec![
                "<local>".into(),
                "192.168.*.*".into(),
                "10.*.1.*".into(),
                "*.lan".into(),
                "http://internal.corp:8080".into(),
            ],
        };
        assert!(proxy.should_bypass("localhost"));
        assert!(proxy.should_bypass("nas"));
        assert!(proxy.should_bypass("192.168.1.50"));
        assert!(proxy.should_bypass("10.2.1.9"));
        assert!(proxy.should_bypass("files.lan"));
        assert!(proxy.should_bypass("internal.corp"));
        assert!(!proxy.should_bypass("example.com"));
        assert!(!proxy.should_bypass("10.2.2.9"));
    }
}
