use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Router, serve};
use futures_util::TryStreamExt as _;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Debug)]
struct Config {
    bucket: String,
    endpoint: String,
    region: String,
    access_key: String,
    secret_key: String,
    path_style: bool,
    allowed_prefix: Option<String>,
    expiry_secs: u64,
    port: u16,
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_first(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| env_value(name))
}

fn parse_bool(value: Option<String>, default: bool) -> bool {
    match value {
        Some(value) => matches!(
            value.to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        None => default,
    }
}

impl Config {
    fn from_env() -> Result<Self, String> {
        let bucket = env_value("BUCKET").ok_or("missing BUCKET")?;
        let endpoint = env_value("ENDPOINT").ok_or("missing ENDPOINT")?;
        let region = env_value("REGION")
            .or_else(|| env_value("AWS_REGION"))
            .unwrap_or_else(|| "auto".to_string());
        let access_key = env_first(&[
            "READ_ONLY_ACCESS_KEY_ID",
            "ACCESS_KEY_ID",
            "AWS_ACCESS_KEY_ID",
        ])
        .ok_or("missing ACCESS_KEY_ID or READ_ONLY_ACCESS_KEY_ID")?;
        let secret_key = env_first(&[
            "READ_ONLY_SECRET_ACCESS_KEY",
            "SECRET_ACCESS_KEY",
            "AWS_SECRET_ACCESS_KEY",
        ])
        .ok_or("missing SECRET_ACCESS_KEY or READ_ONLY_SECRET_ACCESS_KEY")?;
        let path_style = parse_bool(env_value("S3_PATH_STYLE"), false);
        let allowed_prefix = env_value("ALLOWED_PREFIX")
            .map(|prefix| prefix.trim_matches('/').to_string())
            .filter(|prefix| !prefix.is_empty());
        let expiry_secs = env_value("PRESIGN_EXPIRY_SECS")
            .map(|value| {
                value
                    .parse::<u64>()
                    .map_err(|_| format!("invalid PRESIGN_EXPIRY_SECS: {value:?}"))
            })
            .transpose()?
            .unwrap_or(3600)
            .clamp(60, 604_800);
        let port = env_value("PORT")
            .map(|value| {
                value
                    .parse::<u16>()
                    .map_err(|_| format!("invalid PORT: {value:?}"))
            })
            .transpose()?
            .unwrap_or(8080);
        Ok(Self {
            bucket,
            endpoint,
            region,
            access_key,
            secret_key,
            path_style,
            allowed_prefix,
            expiry_secs,
            port,
        })
    }
}

struct Proxy {
    config: Config,
    client: reqwest::Client,
}

impl Proxy {
    fn new(config: Config) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .user_agent("outtakes-share-proxy/0.1")
            .build()
            .map_err(|err| format!("build HTTP client: {err}"))?;
        Ok(Self { config, client })
    }
}

fn percent_encode(value: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b'/' if !encode_slash => out.push('/'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn encode_key_path(key: &str) -> String {
    key.split('/')
        .map(|segment| percent_encode(segment, true))
        .collect::<Vec<_>>()
        .join("/")
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac accepts any key");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn validate_key(cfg: &Config, key: &str) -> Result<(), &'static str> {
    if key.is_empty() || key.starts_with('/') || key.ends_with('/') || key.contains('\0') {
        return Err("invalid object key");
    }
    if key.split('/').any(|segment| {
        segment.is_empty() || segment == "." || segment == ".." || segment.contains('\\')
    }) {
        return Err("invalid object key");
    }
    if let Some(prefix) = &cfg.allowed_prefix
        && key != prefix
        && !key.starts_with(&format!("{prefix}/"))
    {
        return Err("object key is outside the allowed prefix");
    }
    Ok(())
}

fn presign_at(
    cfg: &Config,
    method: &str,
    key: &str,
    now_epoch_secs: i64,
) -> Result<String, String> {
    let endpoint = url::Url::parse(&cfg.endpoint)
        .map_err(|_| format!("invalid ENDPOINT {:?}", cfg.endpoint))?;
    let scheme = endpoint.scheme();
    let base_host = endpoint
        .host_str()
        .ok_or_else(|| format!("invalid ENDPOINT {:?}", cfg.endpoint))?;
    let base_path = endpoint.path().trim_end_matches('/');
    let encoded_key = encode_key_path(key);

    let (authority, canonical_uri) = if cfg.path_style {
        let authority = match endpoint.port() {
            Some(port) => format!("{base_host}:{port}"),
            None => base_host.to_string(),
        };
        let path = format!(
            "{}/{}/{}",
            base_path,
            percent_encode(&cfg.bucket, true),
            encoded_key
        );
        (authority, path)
    } else {
        let prefix = format!("{}.", cfg.bucket);
        let virtual_host = if base_host.starts_with(&prefix) {
            base_host.to_string()
        } else {
            format!("{prefix}{base_host}")
        };
        let authority = match endpoint.port() {
            Some(port) => format!("{virtual_host}:{port}"),
            None => virtual_host,
        };
        (authority, format!("{base_path}/{encoded_key}"))
    };

    let now_dt = chrono::DateTime::from_timestamp(now_epoch_secs, 0)
        .ok_or_else(|| "invalid signing time".to_string())?;
    let amz_date = now_dt.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now_dt.format("%Y%m%d").to_string();
    let scope = format!("{date_stamp}/{}/s3/aws4_request", cfg.region);
    let credential = format!("{}/{}", cfg.access_key, scope);
    let signed_headers = "host";

    let mut params = [
        ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
        ("X-Amz-Credential", credential),
        ("X-Amz-Date", amz_date.clone()),
        ("X-Amz-Expires", cfg.expiry_secs.to_string()),
        ("X-Amz-SignedHeaders", signed_headers.to_string()),
    ];
    params.sort_by(|left, right| left.0.cmp(right.0));
    let canonical_query = params
        .iter()
        .map(|(name, value)| {
            format!(
                "{}={}",
                percent_encode(name, true),
                percent_encode(value, true)
            )
        })
        .collect::<Vec<_>>()
        .join("&");

    let canonical_headers = format!("host:{authority}\n");
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\nUNSIGNED-PAYLOAD"
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let k_date = hmac_sha256(
        format!("AWS4{}", cfg.secret_key).as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, cfg.region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));
    Ok(format!(
        "{scheme}://{authority}{canonical_uri}?{canonical_query}&X-Amz-Signature={signature}"
    ))
}

async fn health() -> impl IntoResponse {
    (StatusCode::OK, "ok\n")
}

fn error_response(status: StatusCode, message: &'static str) -> Response {
    (status, message).into_response()
}

async fn content(
    State(proxy): State<Arc<Proxy>>,
    method: Method,
    Path(key): Path<String>,
    request_headers: HeaderMap,
) -> Response {
    let cfg = &proxy.config;
    if let Err(message) = validate_key(cfg, &key) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let method_name = match method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        _ => return error_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let location = match presign_at(cfg, method_name, &key, now) {
        Ok(location) => location,
        Err(err) => {
            eprintln!("outtakes-share-proxy: presign {key:?}: {err}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "could not sign URL");
        }
    };
    let upstream_method = if method == Method::HEAD {
        reqwest::Method::HEAD
    } else {
        reqwest::Method::GET
    };
    let mut upstream_request = proxy.client.request(upstream_method, &location);
    if method == Method::GET
        && let Some(range) = request_headers.get(header::RANGE)
    {
        upstream_request = upstream_request.header(reqwest::header::RANGE, range);
    }
    let upstream = match upstream_request.send().await {
        Ok(response) => response,
        Err(err) => {
            eprintln!("outtakes-share-proxy: fetch {key:?}: {err}");
            return error_response(StatusCode::BAD_GATEWAY, "could not reach object storage");
        }
    };
    let status = upstream.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return error_response(StatusCode::NOT_FOUND, "object not found");
    }
    if status != reqwest::StatusCode::OK
        && status != reqwest::StatusCode::PARTIAL_CONTENT
        && status != reqwest::StatusCode::RANGE_NOT_SATISFIABLE
    {
        eprintln!("outtakes-share-proxy: upstream {key:?}: {status}");
        return error_response(StatusCode::BAD_GATEWAY, "object storage request failed");
    }
    let upstream_headers = upstream.headers();
    let mut response = Response::builder().status(status.as_u16());
    let copy_headers = [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::ETAG,
        header::LAST_MODIFIED,
    ];
    for name in copy_headers {
        if let Some(value) = upstream_headers.get(&name) {
            response = response.header(&name, value);
        }
    }
    if !upstream_headers.contains_key(header::CONTENT_TYPE) {
        let content_type = if key.to_ascii_lowercase().ends_with(".mp4") {
            "video/mp4"
        } else {
            "application/octet-stream"
        };
        response = response.header(header::CONTENT_TYPE, content_type);
    }
    if !upstream_headers.contains_key(header::ACCEPT_RANGES) {
        response = response.header(header::ACCEPT_RANGES, "bytes");
    }
    let filename = key
        .rsplit('/')
        .next()
        .unwrap_or("video.mp4")
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect::<String>();
    if let Ok(disposition) = HeaderValue::from_str(&format!("inline; filename=\"{filename}\"")) {
        response = response.header(header::CONTENT_DISPOSITION, disposition);
    }
    response = response.header(header::CACHE_CONTROL, "public, max-age=300");
    let mut response = response.body(Body::empty()).unwrap_or_else(|_| {
        error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not build response",
        )
    });
    if method == Method::HEAD {
        return response;
    }
    let stream = upstream.bytes_stream().map_err(std::io::Error::other);
    *response.body_mut() = Body::from_stream(stream);
    response
}

fn app(proxy: Arc<Proxy>) -> Router {
    Router::new()
        .route("/healthz", get(health))
        .route("/{*key}", get(content).head(content))
        .with_state(proxy)
}

#[tokio::main]
async fn main() {
    let cfg = match Config::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("outtakes-share-proxy: {err}");
            std::process::exit(1);
        }
    };
    let proxy = match Proxy::new(cfg) {
        Ok(proxy) => Arc::new(proxy),
        Err(err) => {
            eprintln!("outtakes-share-proxy: {err}");
            std::process::exit(1);
        }
    };
    let addr = SocketAddr::from(([0, 0, 0, 0], proxy.config.port));
    eprintln!(
        "outtakes-share-proxy: listening on {addr} for bucket {:?} at {:?} (path_style={})",
        proxy.config.bucket, proxy.config.endpoint, proxy.config.path_style
    );
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("outtakes-share-proxy: bind {addr}: {err}");
            std::process::exit(1);
        }
    };
    if let Err(err) = serve(listener, app(proxy)).await {
        eprintln!("outtakes-share-proxy: serve: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(path_style: bool) -> Config {
        Config {
            bucket: "my-bucket-hash".to_string(),
            endpoint: "https://t3.storageapi.dev".to_string(),
            region: "auto".to_string(),
            access_key: "AKID".to_string(),
            secret_key: "SECRET".to_string(),
            path_style,
            allowed_prefix: Some("clips".to_string()),
            expiry_secs: 3600,
            port: 8080,
        }
    }

    #[test]
    fn validates_keys_and_prefix() {
        let cfg = config(false);
        assert!(validate_key(&cfg, "clips/one/file.mp4").is_ok());
        assert!(validate_key(&cfg, "clips").is_ok());
        assert!(validate_key(&cfg, "other/file.mp4").is_err());
        assert!(validate_key(&cfg, "clips/../secret").is_err());
        assert!(validate_key(&cfg, "/clips/file.mp4").is_err());
        assert!(validate_key(&cfg, "clips//file.mp4").is_err());
        assert!(validate_key(&cfg, "").is_err());
    }

    #[test]
    fn presigns_virtual_host_and_path_style() {
        let virtual_url =
            presign_at(&config(false), "GET", "clips/a b.mp4", 1_700_000_000).unwrap();
        assert!(
            virtual_url.starts_with(
                "https://my-bucket-hash.t3.storageapi.dev/clips/a%20b.mp4?X-Amz-Algorithm=AWS4-HMAC-SHA256&"
            ),
            "{virtual_url}"
        );
        assert!(
            virtual_url.contains("X-Amz-Credential=AKID%2F20231114%2Fauto%2Fs3%2Faws4_request")
        );
        assert!(virtual_url.contains("X-Amz-Expires=3600"));
        assert!(virtual_url.contains("X-Amz-SignedHeaders=host"));
        let signature = virtual_url
            .split("X-Amz-Signature=")
            .nth(1)
            .expect("signature");
        assert_eq!(signature.len(), 64);
        assert!(signature.bytes().all(|byte| byte.is_ascii_hexdigit()));

        let path_url = presign_at(&config(true), "GET", "clips/a.mp4", 1_700_000_000).unwrap();
        assert!(
            path_url.starts_with(
                "https://t3.storageapi.dev/my-bucket-hash/clips/a.mp4?X-Amz-Algorithm=AWS4-HMAC-SHA256&"
            ),
            "{path_url}"
        );
        assert_ne!(virtual_url, path_url);
        let head_url = presign_at(&config(false), "HEAD", "clips/a b.mp4", 1_700_000_000).unwrap();
        assert_ne!(head_url, virtual_url);
        assert!(head_url.contains("X-Amz-Signature="));
    }

    #[test]
    fn does_not_double_prefix_bucket_subdomain() {
        let mut cfg = config(false);
        cfg.endpoint = "https://my-bucket-hash.t3.storageapi.dev".to_string();
        let url = presign_at(&cfg, "GET", "clips/a.mp4", 1_700_000_000).unwrap();
        assert!(url.starts_with("https://my-bucket-hash.t3.storageapi.dev/clips/a.mp4?"));
        assert!(!url.contains("my-bucket-hash.my-bucket-hash"));
    }

    #[test]
    fn parses_bool_values() {
        assert!(!parse_bool(None, false));
        assert!(parse_bool(Some("true".to_string()), false));
        assert!(parse_bool(Some("1".to_string()), false));
        assert!(!parse_bool(Some("false".to_string()), true));
    }
}
