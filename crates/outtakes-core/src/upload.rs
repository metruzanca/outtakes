use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::config::{S3Config, Secrets};

type HmacSha256 = Hmac<Sha256>;

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac accepts any key");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    let sum = Sha256::digest(data);
    hex::encode(sum)
}

fn escape_path_segment(segment: &str) -> String {
    let mut out = String::new();
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn escape_key_path(key: &str) -> String {
    key.split('/')
        .map(escape_path_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Uploads share copies to an S3-compatible endpoint using path-style or
/// virtual-hosted-style URLs and static SigV4 credentials.
#[derive(Clone, Debug)]
pub struct S3Uploader {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub public_base_url: String,
    pub path_style: bool,
    pub access_key: String,
    pub secret_key: String,
    pub client: reqwest::Client,
    /// Fixed timestamp for deterministic tests.
    pub now_epoch_secs: Option<i64>,
}

impl S3Uploader {
    pub fn new(cfg: &S3Config, secrets: &Secrets) -> Result<Self, String> {
        let uploader = Self {
            endpoint: cfg.endpoint.clone(),
            region: if cfg.region.is_empty() {
                "us-east-1".to_string()
            } else {
                cfg.region.clone()
            },
            bucket: cfg.bucket.clone(),
            prefix: cfg.prefix.trim_matches('/').to_string(),
            public_base_url: crate::config::normalize_public_base_url(&cfg.public_base_url),
            path_style: cfg.path_style,
            access_key: secrets.s3_access_key.clone(),
            secret_key: secrets.s3_secret_key.clone(),
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(600))
                .build()
                .map_err(|e| e.to_string())?,
            now_epoch_secs: None,
        };
        uploader.validate()?;
        Ok(uploader)
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut missing = Vec::new();
        if self.endpoint.trim().is_empty() {
            missing.push("endpoint");
        }
        if self.bucket.trim().is_empty() {
            missing.push("bucket");
        }
        if self.access_key.trim().is_empty() {
            missing.push("access key");
        }
        if self.secret_key.trim().is_empty() {
            missing.push("secret key");
        }
        if self.public_base_url.is_empty() {
            missing.push("public base URL");
        }
        if !missing.is_empty() {
            return Err(format!("S3 share settings missing: {}", missing.join(", ")));
        }
        let endpoint = url::Url::parse(&self.endpoint)
            .map_err(|_| format!("invalid S3 endpoint {:?}", self.endpoint))?;
        if endpoint.scheme().is_empty() || endpoint.host_str().is_none() {
            return Err(format!("invalid S3 endpoint {:?}", self.endpoint));
        }
        Ok(())
    }

    pub fn object_key(&self, active_file: &str, preset: &str) -> String {
        let stem = Path::new(active_file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut parts = Vec::new();
        if !self.prefix.is_empty() {
            parts.push(self.prefix.trim_matches('/').to_string());
        }
        let stem = crate::slugify(&stem);
        let preset = crate::slugify(preset);
        let file = if preset.is_empty() {
            format!("{stem}.mp4")
        } else {
            format!("{stem}-{preset}.mp4")
        };
        parts.push(file);
        parts.join("/")
    }

    pub fn public_url(&self, key: &str) -> String {
        format!(
            "{}/{}",
            self.public_base_url.trim_end_matches('/'),
            escape_key_path(key)
        )
    }

    pub async fn put_file(&self, file_path: &Path, key: &str) -> Result<String, String> {
        let data = tokio::fs::read(file_path)
            .await
            .map_err(|e| e.to_string())?;
        self.put_bytes(&data, key, "video/mp4").await
    }

    fn object_url(&self, key: &str) -> Result<url::Url, String> {
        let mut endpoint = url::Url::parse(&self.endpoint)
            .map_err(|_| format!("invalid S3 endpoint {:?}", self.endpoint))?;
        let base_path = endpoint.path().trim_end_matches('/').to_string();
        if self.path_style {
            let object_path = format!("{base_path}/{}/{}", self.bucket, key);
            endpoint.set_path(&object_path);
        } else {
            let host = endpoint
                .host_str()
                .ok_or_else(|| format!("invalid S3 endpoint {:?}", self.endpoint))?
                .to_string();
            let prefix = format!("{}.", self.bucket);
            if !host.starts_with(&prefix) {
                let virtual_host = format!("{prefix}{host}");
                endpoint
                    .set_host(Some(&virtual_host))
                    .map_err(|_| format!("invalid S3 bucket host {virtual_host:?}"))?;
            }
            endpoint.set_path(&format!("{base_path}/{key}"));
        }
        endpoint.set_query(None);
        Ok(endpoint)
    }

    pub async fn put_bytes(
        &self,
        data: &[u8],
        key: &str,
        content_type: &str,
    ) -> Result<String, String> {
        self.validate()?;
        let endpoint = self.object_url(key)?;

        let now = self.now_epoch_secs.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        });
        let now_dt = chrono::DateTime::from_timestamp(now, 0)
            .unwrap_or_else(|| chrono::DateTime::from_timestamp(0, 0).unwrap());
        let amz_date = now_dt.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now_dt.format("%Y%m%d").to_string();
        let payload_hash = sha256_hex(data);
        let host = endpoint
            .host_str()
            .map(|h| match endpoint.port() {
                Some(p) => format!("{h}:{p}"),
                None => h.to_string(),
            })
            .unwrap_or_default();
        let canonical_uri = endpoint.path().to_string();
        let signed_headers = "host;x-amz-content-sha256;x-amz-date";
        let canonical_headers =
            format!("host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
        let canonical_request = [
            "PUT".to_string(),
            canonical_uri,
            String::new(),
            canonical_headers,
            signed_headers.to_string(),
            payload_hash.clone(),
        ]
        .join("\n");
        let scope = format!("{date_stamp}/{}/s3/aws4_request", self.region);
        let string_to_sign = [
            "AWS4-HMAC-SHA256".to_string(),
            amz_date.clone(),
            scope.clone(),
            sha256_hex(canonical_request.as_bytes()),
        ]
        .join("\n");
        let k_date = hmac_sha256(
            format!("AWS4{}", self.secret_key).as_bytes(),
            date_stamp.as_bytes(),
        );
        let k_region = hmac_sha256(&k_date, self.region.as_bytes());
        let k_service = hmac_sha256(&k_region, b"s3");
        let k_signing = hmac_sha256(&k_service, b"aws4_request");
        let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));
        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
            self.access_key, scope, signed_headers, signature
        );

        let req = self
            .client
            .put(endpoint)
            .header("Content-Type", content_type)
            .header("X-Amz-Content-Sha256", &payload_hash)
            .header("X-Amz-Date", &amz_date)
            .header("Authorization", auth)
            .body(data.to_vec());
        let resp = req.send().await.map_err(|e| e.to_string())?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let body = body.trim();
            return Err(format!(
                "S3 upload failed: HTTP {}: {}",
                status.as_u16(),
                body
            ));
        }
        Ok(self.public_url(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_object_keys_and_urls() {
        let cfg = S3Config {
            endpoint: "https://s3.example.com".to_string(),
            region: "us-east-1".to_string(),
            bucket: "clips".to_string(),
            prefix: "clips".to_string(),
            public_base_url: "https://media.example.com/".to_string(),
            path_style: true,
        };
        let secrets = Secrets {
            s3_access_key: "a".to_string(),
            s3_secret_key: "b".to_string(),
        };
        let uploader = S3Uploader::new(&cfg, &secrets).unwrap();
        let key = uploader.object_key("Outtakes_2026-12-14_19-30-00_Overwatch-2_v2.mp4", "good");
        assert_eq!(
            key,
            "clips/Outtakes-2026-12-14-19-30-00-Overwatch-2-v2-good.mp4"
        );
        assert_eq!(
            uploader.public_url("clips/a b/c.mp4"),
            "https://media.example.com/clips/a%20b/c.mp4"
        );
        assert_eq!(
            uploader.object_url("clips/a.mp4").unwrap().as_str(),
            "https://s3.example.com/clips/clips/a.mp4"
        );

        let mut virtual_cfg = cfg.clone();
        virtual_cfg.endpoint = "https://t3.storageapi.dev".to_string();
        virtual_cfg.bucket = "my-bucket-hash".to_string();
        virtual_cfg.path_style = false;
        let virtual_uploader = S3Uploader::new(&virtual_cfg, &secrets).unwrap();
        assert_eq!(
            virtual_uploader.object_url("clips/a.mp4").unwrap().as_str(),
            "https://my-bucket-hash.t3.storageapi.dev/clips/a.mp4"
        );
        virtual_cfg.endpoint = "https://my-bucket-hash.t3.storageapi.dev".to_string();
        let already_virtual = S3Uploader::new(&virtual_cfg, &secrets).unwrap();
        assert_eq!(
            already_virtual.object_url("clips/a.mp4").unwrap().as_str(),
            "https://my-bucket-hash.t3.storageapi.dev/clips/a.mp4"
        );

        let short_cfg = S3Config {
            endpoint: "https://s3.example.com".to_string(),
            region: "us-east-1".to_string(),
            bucket: "clips".to_string(),
            prefix: String::new(),
            public_base_url: "outtakes.zanca.dev/".to_string(),
            path_style: true,
        };
        let short = S3Uploader::new(&short_cfg, &secrets).unwrap();
        let file = "Outtakes_2026-12-27_00-13-30_Helldivers-2_v2.mp4";
        let key = short.object_key(file, "small");
        assert_eq!(
            key,
            "Outtakes-2026-12-27-00-13-30-Helldivers-2-v2-small.mp4"
        );
        assert_eq!(
            short.public_url(&key),
            "https://outtakes.zanca.dev/Outtakes-2026-12-27-00-13-30-Helldivers-2-v2-small.mp4"
        );
    }
}
