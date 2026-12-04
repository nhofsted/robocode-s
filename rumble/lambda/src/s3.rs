// SPDX-License-Identifier: EPL-2.0

//! S3 (spec §8): the objects the Lambdas read and write, behind [`Objects`] (sync, like the
//! core's `Store`), with the S3 implementation and an in-memory one for tests. Conditional
//! GETs by ETag (plan and config reloads), presigned PUTs with `Content-Length` and
//! `x-amz-checksum-sha256` signed (uploads, recordings), HeadObject with `ChecksumMode`
//! (`recordings/done`).

use crate::block_on;
use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::primitives::ByteStream;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rumble_core::results::Presigned;
use rumble_core::store::rfc3339;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

/// Cache-Control of jars and recordings (§8, §12.5).
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";
pub const JAR_TYPE: &str = "application/java-archive";
pub const TRACK_TYPE: &str = "application/octet-stream";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bucket {
    /// Served by CloudFront: `jars/`, `rec/`.
    Jars,
    /// Private: `state/`, `uploads/`.
    State,
    /// The site (`data/v1/`), written by `publish` only.
    Site,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fetched {
    Missing,
    /// The ETag given still matches.
    NotModified,
    Found {
        bytes: Vec<u8>,
        etag: String,
    },
}

/// What a presigned PUT signs besides the key.
#[derive(Clone, Debug, PartialEq)]
pub struct PutSpec {
    pub size: u64,
    /// The SHA-256 of the body, base64.
    pub sha256_b64: String,
    pub content_type: String,
    pub cache_control: Option<String>,
}

pub type S3Result<T> = Result<T, String>;

pub trait Objects: Send + Sync {
    /// GET, conditional on `if_none_match` if given.
    fn get(&self, bucket: Bucket, key: &str, if_none_match: Option<&str>) -> S3Result<Fetched>;
    /// GETs of many keys, results in `keys` order; S3 runs [`GET_MANY_CONCURRENCY`] at a time.
    fn get_many(&self, bucket: Bucket, keys: &[String]) -> Vec<S3Result<Fetched>> {
        keys.iter().map(|key| self.get(bucket, key, None)).collect()
    }
    /// PUT with the body's SHA-256 checksum.
    fn put(
        &self,
        bucket: Bucket,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        cache_control: Option<&str>,
    ) -> S3Result<()>;
    /// PUTs a robot jar into the jars bucket: jar type, immutable, and saved by browsers and
    /// `curl -OJ` as `file_name` (`Content-Disposition`) instead of `<sha256>.jar`.
    fn put_jar(&self, key: &str, bytes: &[u8], file_name: &str) -> S3Result<()>;
    /// HeadObject: whether the object exists.
    fn exists(&self, bucket: Bucket, key: &str) -> S3Result<bool>;
    /// HeadObject with `ChecksumMode=ENABLED`: `None` if missing, else its `ChecksumSHA256`.
    fn head_checksum(&self, bucket: Bucket, key: &str) -> S3Result<Option<Option<String>>>;
    fn delete(&self, bucket: Bucket, key: &str) -> S3Result<()>;
    /// Deletes `keys` (missing ones too): S3 in DeleteObjects requests of 1,000 keys.
    fn delete_many(&self, bucket: Bucket, keys: &[String]) -> S3Result<()> {
        for key in keys {
            self.delete(bucket, key)?;
        }
        Ok(())
    }
    /// ListObjectsV2 of a prefix, all pages: the keys in key order.
    fn list(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<String>>;
    /// Like [`list`](Objects::list), with each object's ETag (the same listing request).
    fn list_etags(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<(String, String)>>;
    /// A presigned PUT valid `expires_in` seconds from `now`.
    fn presign_put(
        &self,
        bucket: Bucket,
        key: &str,
        spec: &PutSpec,
        expires_in: u64,
        now: u64,
    ) -> S3Result<Presigned>;
}

impl<O: Objects + ?Sized> Objects for std::sync::Arc<O> {
    fn get(&self, bucket: Bucket, key: &str, if_none_match: Option<&str>) -> S3Result<Fetched> {
        (**self).get(bucket, key, if_none_match)
    }
    fn get_many(&self, bucket: Bucket, keys: &[String]) -> Vec<S3Result<Fetched>> {
        (**self).get_many(bucket, keys)
    }
    fn put(
        &self,
        bucket: Bucket,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        cache_control: Option<&str>,
    ) -> S3Result<()> {
        (**self).put(bucket, key, bytes, content_type, cache_control)
    }
    fn put_jar(&self, key: &str, bytes: &[u8], file_name: &str) -> S3Result<()> {
        (**self).put_jar(key, bytes, file_name)
    }
    fn exists(&self, bucket: Bucket, key: &str) -> S3Result<bool> {
        (**self).exists(bucket, key)
    }
    fn head_checksum(&self, bucket: Bucket, key: &str) -> S3Result<Option<Option<String>>> {
        (**self).head_checksum(bucket, key)
    }
    fn delete(&self, bucket: Bucket, key: &str) -> S3Result<()> {
        (**self).delete(bucket, key)
    }
    fn delete_many(&self, bucket: Bucket, keys: &[String]) -> S3Result<()> {
        (**self).delete_many(bucket, keys)
    }
    fn list(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<String>> {
        (**self).list(bucket, prefix)
    }
    fn list_etags(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<(String, String)>> {
        (**self).list_etags(bucket, prefix)
    }
    fn presign_put(
        &self,
        bucket: Bucket,
        key: &str,
        spec: &PutSpec,
        expires_in: u64,
        now: u64,
    ) -> S3Result<Presigned> {
        (**self).presign_put(bucket, key, spec, expires_in, now)
    }
}

/// The SHA-256 of bytes in S3's checksum form.
pub fn sha256_b64(bytes: &[u8]) -> String {
    STANDARD.encode(Sha256::digest(bytes))
}

/// The name a robot jar is saved under: classic's `classname_version.jar`
/// (`jd.MyRobot_1.2.jar`), with characters that are unsafe in a file name or a quoted
/// header (a version is any printable ASCII but a comma) replaced by `_`.
pub fn jar_file_name(bot_id: &str, version: &str) -> String {
    let safe = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '$' | '+') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    format!("{}_{}.jar", safe(bot_id), safe(version))
}

/// `Content-Disposition` for a download saved as `file_name` (already safe: no quotes).
pub fn attachment(file_name: &str) -> String {
    format!("attachment; filename=\"{file_name}\"")
}

/// The MD5 of bytes in hex: S3's ETag of an object put in one part (SSE-S3).
pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::Digest;
    md5::Md5::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether an ETag (quoted or not) is the MD5 of `bytes`, i.e. the object holds them.
pub fn etag_matches(etag: &str, bytes: &[u8]) -> bool {
    etag.trim_matches('"').eq_ignore_ascii_case(&md5_hex(bytes))
}

/// S3 itself.
pub struct S3Objects {
    client: aws_sdk_s3::Client,
    jars: String,
    state: String,
    site: String,
}

impl S3Objects {
    pub fn new(client: aws_sdk_s3::Client, jars_bucket: &str, state_bucket: &str) -> S3Objects {
        S3Objects {
            client,
            jars: jars_bucket.to_string(),
            state: state_bucket.to_string(),
            site: String::new(),
        }
    }

    /// With the site bucket (the `batch` Lambda's `publish`).
    pub fn with_site(mut self, site_bucket: &str) -> S3Objects {
        self.site = site_bucket.to_string();
        self
    }

    /// The S3 client configuration the Lambdas use: checksums only when an operation
    /// requires them (otherwise presigned PUTs would also sign a CRC of an empty body).
    pub fn client(config: &aws_config::SdkConfig, path_style: bool) -> aws_sdk_s3::Client {
        let s3 = aws_sdk_s3::config::Builder::from(config)
            .request_checksum_calculation(
                aws_sdk_s3::config::RequestChecksumCalculation::WhenRequired,
            )
            .response_checksum_validation(
                aws_sdk_s3::config::ResponseChecksumValidation::WhenRequired,
            )
            .force_path_style(path_style)
            .build();
        aws_sdk_s3::Client::from_conf(s3)
    }

    /// ListObjectsV2, all pages: key and ETag.
    fn list_objects(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<(String, String)>> {
        block_on(async {
            let mut keys = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let output = self
                    .client
                    .list_objects_v2()
                    .bucket(self.bucket(bucket))
                    .prefix(prefix)
                    .set_continuation_token(token.take())
                    .send()
                    .await
                    .map_err(|e| format!("S3 LIST {prefix}: {}", describe(&e)))?;
                keys.extend(
                    output.contents().iter().filter_map(|o| {
                        Some((o.key.clone()?, o.e_tag.clone().unwrap_or_default()))
                    }),
                );
                match output.next_continuation_token {
                    Some(next) if output.is_truncated == Some(true) => token = Some(next),
                    _ => break,
                }
            }
            Ok(keys)
        })
    }

    fn bucket(&self, bucket: Bucket) -> &str {
        match bucket {
            Bucket::Jars => &self.jars,
            Bucket::State => &self.state,
            Bucket::Site => &self.site,
        }
    }
}

fn describe<E: std::error::Error>(e: &E) -> String {
    aws_sdk_s3::error::DisplayErrorContext(e).to_string()
}

fn raw_status<E>(
    e: &aws_sdk_s3::error::SdkError<E, aws_sdk_s3::config::http::HttpResponse>,
) -> Option<u16> {
    e.raw_response().map(|r| r.status().as_u16())
}

/// Concurrent GETs of [`Objects::get_many`].
pub const GET_MANY_CONCURRENCY: usize = 32;

async fn get_object(
    client: aws_sdk_s3::Client,
    bucket: String,
    key: String,
    if_none_match: Option<String>,
) -> S3Result<Fetched> {
    let request = client
        .get_object()
        .bucket(bucket)
        .key(&key)
        .set_if_none_match(if_none_match);
    match request.send().await {
        Ok(output) => {
            let etag = output.e_tag.clone().unwrap_or_default();
            let bytes = output
                .body
                .collect()
                .await
                .map_err(|e| format!("S3 GET {key}: {e}"))?
                .into_bytes()
                .to_vec();
            Ok(Fetched::Found { bytes, etag })
        }
        Err(e) => match raw_status(&e) {
            Some(304) => Ok(Fetched::NotModified),
            Some(404) => Ok(Fetched::Missing),
            _ if e.as_service_error().is_some_and(|s| s.is_no_such_key()) => Ok(Fetched::Missing),
            _ => Err(format!("S3 GET {key}: {}", describe(&e))),
        },
    }
}

impl Objects for S3Objects {
    fn get(&self, bucket: Bucket, key: &str, if_none_match: Option<&str>) -> S3Result<Fetched> {
        block_on(get_object(
            self.client.clone(),
            self.bucket(bucket).to_string(),
            key.to_string(),
            if_none_match.map(str::to_string),
        ))
    }

    fn get_many(&self, bucket: Bucket, keys: &[String]) -> Vec<S3Result<Fetched>> {
        block_on(async {
            let mut results: Vec<Option<S3Result<Fetched>>> = vec![None; keys.len()];
            let mut tasks = tokio::task::JoinSet::new();
            let mut next = 0;
            loop {
                while next < keys.len() && tasks.len() < GET_MANY_CONCURRENCY {
                    let get = get_object(
                        self.client.clone(),
                        self.bucket(bucket).to_string(),
                        keys[next].clone(),
                        None,
                    );
                    let i = next;
                    tasks.spawn(async move { (i, get.await) });
                    next += 1;
                }
                match tasks.join_next().await {
                    Some(Ok((i, result))) => results[i] = Some(result),
                    Some(Err(e)) => return vec![Err(format!("S3 GET task: {e}")); keys.len()],
                    None => break,
                }
            }
            results
                .into_iter()
                .map(|r| r.expect("every key fetched"))
                .collect()
        })
    }

    fn put(
        &self,
        bucket: Bucket,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        cache_control: Option<&str>,
    ) -> S3Result<()> {
        block_on(async {
            self.client
                .put_object()
                .bucket(self.bucket(bucket))
                .key(key)
                .content_type(content_type)
                .set_cache_control(cache_control.map(str::to_string))
                .checksum_sha256(sha256_b64(bytes))
                .body(ByteStream::from(bytes.to_vec()))
                .send()
                .await
                .map(|_| ())
                .map_err(|e| format!("S3 PUT {key}: {}", describe(&e)))
        })
    }

    fn put_jar(&self, key: &str, bytes: &[u8], file_name: &str) -> S3Result<()> {
        block_on(async {
            self.client
                .put_object()
                .bucket(&self.jars)
                .key(key)
                .content_type(JAR_TYPE)
                .cache_control(IMMUTABLE)
                .content_disposition(attachment(file_name))
                .checksum_sha256(sha256_b64(bytes))
                .body(ByteStream::from(bytes.to_vec()))
                .send()
                .await
                .map(|_| ())
                .map_err(|e| format!("S3 PUT {key}: {}", describe(&e)))
        })
    }

    fn exists(&self, bucket: Bucket, key: &str) -> S3Result<bool> {
        Ok(self.head_checksum(bucket, key)?.is_some())
    }

    fn head_checksum(&self, bucket: Bucket, key: &str) -> S3Result<Option<Option<String>>> {
        block_on(async {
            match self
                .client
                .head_object()
                .bucket(self.bucket(bucket))
                .key(key)
                .checksum_mode(aws_sdk_s3::types::ChecksumMode::Enabled)
                .send()
                .await
            {
                Ok(output) => Ok(Some(output.checksum_sha256)),
                Err(e) if raw_status(&e) == Some(404) => Ok(None),
                Err(e) if e.as_service_error().is_some_and(|s| s.is_not_found()) => Ok(None),
                Err(e) => Err(format!("S3 HEAD {key}: {}", describe(&e))),
            }
        })
    }

    fn delete(&self, bucket: Bucket, key: &str) -> S3Result<()> {
        block_on(async {
            self.client
                .delete_object()
                .bucket(self.bucket(bucket))
                .key(key)
                .send()
                .await
                .map(|_| ())
                .map_err(|e| format!("S3 DELETE {key}: {}", describe(&e)))
        })
    }

    fn delete_many(&self, bucket: Bucket, keys: &[String]) -> S3Result<()> {
        use aws_sdk_s3::types::{Delete, ObjectIdentifier};
        for chunk in keys.chunks(1000) {
            let objects = chunk
                .iter()
                .map(|k| ObjectIdentifier::builder().key(k).build())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("S3 DeleteObjects: {e}"))?;
            let delete = Delete::builder()
                .set_objects(Some(objects))
                .quiet(true)
                .build()
                .map_err(|e| format!("S3 DeleteObjects: {e}"))?;
            let errors = block_on(async {
                self.client
                    .delete_objects()
                    .bucket(self.bucket(bucket))
                    .delete(delete)
                    .send()
                    .await
                    .map_err(|e| format!("S3 DeleteObjects: {}", describe(&e)))
            })?;
            if let Some(e) = errors.errors().first() {
                return Err(format!(
                    "S3 DeleteObjects: {} errors, first {}: {}",
                    errors.errors().len(),
                    e.key().unwrap_or("?"),
                    e.message().unwrap_or("?")
                ));
            }
        }
        Ok(())
    }

    fn list(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<String>> {
        Ok(self
            .list_objects(bucket, prefix)?
            .into_iter()
            .map(|(key, _)| key)
            .collect())
    }

    fn list_etags(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<(String, String)>> {
        self.list_objects(bucket, prefix)
    }

    fn presign_put(
        &self,
        bucket: Bucket,
        key: &str,
        spec: &PutSpec,
        expires_in: u64,
        now: u64,
    ) -> S3Result<Presigned> {
        block_on(async {
            let config = PresigningConfig::builder()
                .start_time(std::time::UNIX_EPOCH + Duration::from_secs(now))
                .expires_in(Duration::from_secs(expires_in))
                .build()
                .map_err(|e| e.to_string())?;
            let request = self
                .client
                .put_object()
                .bucket(self.bucket(bucket))
                .key(key)
                .content_length(spec.size as i64)
                .checksum_sha256(&spec.sha256_b64)
                .content_type(&spec.content_type)
                .set_cache_control(spec.cache_control.clone())
                .presigned(config)
                .await
                .map_err(|e| format!("presigning {key}: {}", describe(&e)))?;
            let mut headers = signed_headers(request.uri(), request.headers());
            headers
                .entry("Content-Length".to_string())
                .or_insert_with(|| spec.size.to_string());
            Ok(Presigned {
                url: request.uri().to_string(),
                headers,
                expires: rfc3339(now + expires_in),
            })
        })
    }
}

/// The headers of a presigned request that its `X-Amz-SignedHeaders` names (except `host`),
/// canonically named: what the uploader must send. The SDK also puts unsigned headers on the
/// request, such as `x-amzn-trace-id` from the Lambda's `_X_AMZN_TRACE_ID`; a browser sending
/// those fails the bucket's CORS preflight, so they are left out.
fn signed_headers<'a>(
    uri: &str,
    headers: impl Iterator<Item = (&'a str, &'a str)>,
) -> BTreeMap<String, String> {
    let signed: Vec<String> = url::Url::parse(uri)
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(k, _)| k == "X-Amz-SignedHeaders")
                .map(|(_, v)| v.split(';').map(str::to_ascii_lowercase).collect())
        })
        .unwrap_or_default();
    headers
        .filter(|(name, _)| {
            let name = name.to_ascii_lowercase();
            name != "host" && signed.contains(&name)
        })
        .map(|(name, value)| (canonical_header(name), value.to_string()))
        .collect()
}

/// `content-length` → `Content-Length`; `x-amz-*` headers stay lower case (§5.4 example).
fn canonical_header(name: &str) -> String {
    if name.starts_with("x-amz-") {
        return name.to_string();
    }
    name.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

/// An object of [`MemObjects`].
#[derive(Clone, Debug, PartialEq)]
pub struct MemObject {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub cache_control: Option<String>,
    pub content_disposition: Option<String>,
    pub sha256_b64: String,
    pub etag: String,
}

/// In-memory objects for tests. ETags are the quoted hex MD5 of the body, as S3's.
#[derive(Default)]
pub struct MemObjects {
    pub objects: Mutex<HashMap<(Bucket, String), MemObject>>,
    /// Presigned PUTs handed out: (bucket, key, spec).
    pub presigned: Mutex<Vec<(Bucket, String, PutSpec)>>,
    /// Number of GETs, for the caching tests.
    pub gets: Mutex<u32>,
}

impl MemObjects {
    pub fn new() -> MemObjects {
        MemObjects::default()
    }

    /// What a client's PUT to a presigned URL would store.
    pub fn upload(&self, bucket: Bucket, key: &str, bytes: &[u8]) {
        self.put(bucket, key, bytes, TRACK_TYPE, None).unwrap();
    }

    pub fn object(&self, bucket: Bucket, key: &str) -> Option<MemObject> {
        self.objects
            .lock()
            .unwrap()
            .get(&(bucket, key.to_string()))
            .cloned()
    }

    pub fn keys(&self, bucket: Bucket) -> Vec<String> {
        let mut keys: Vec<String> = self
            .objects
            .lock()
            .unwrap()
            .keys()
            .filter(|(b, _)| *b == bucket)
            .map(|(_, k)| k.clone())
            .collect();
        keys.sort();
        keys
    }
}

impl Objects for MemObjects {
    fn get(&self, bucket: Bucket, key: &str, if_none_match: Option<&str>) -> S3Result<Fetched> {
        *self.gets.lock().unwrap() += 1;
        Ok(match self.object(bucket, key) {
            None => Fetched::Missing,
            Some(object) if Some(object.etag.as_str()) == if_none_match => Fetched::NotModified,
            Some(object) => Fetched::Found {
                bytes: object.bytes,
                etag: object.etag,
            },
        })
    }

    fn put(
        &self,
        bucket: Bucket,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        cache_control: Option<&str>,
    ) -> S3Result<()> {
        let object = MemObject {
            bytes: bytes.to_vec(),
            content_type: content_type.to_string(),
            cache_control: cache_control.map(str::to_string),
            content_disposition: None,
            sha256_b64: sha256_b64(bytes),
            etag: format!("\"{}\"", md5_hex(bytes)),
        };
        self.objects
            .lock()
            .unwrap()
            .insert((bucket, key.to_string()), object);
        Ok(())
    }

    fn put_jar(&self, key: &str, bytes: &[u8], file_name: &str) -> S3Result<()> {
        self.put(Bucket::Jars, key, bytes, JAR_TYPE, Some(IMMUTABLE))?;
        if let Some(object) = self
            .objects
            .lock()
            .unwrap()
            .get_mut(&(Bucket::Jars, key.to_string()))
        {
            object.content_disposition = Some(attachment(file_name));
        }
        Ok(())
    }

    fn exists(&self, bucket: Bucket, key: &str) -> S3Result<bool> {
        Ok(self.object(bucket, key).is_some())
    }

    fn head_checksum(&self, bucket: Bucket, key: &str) -> S3Result<Option<Option<String>>> {
        Ok(self.object(bucket, key).map(|o| Some(o.sha256_b64)))
    }

    fn delete(&self, bucket: Bucket, key: &str) -> S3Result<()> {
        self.objects
            .lock()
            .unwrap()
            .remove(&(bucket, key.to_string()));
        Ok(())
    }

    fn list(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<String>> {
        Ok(self
            .keys(bucket)
            .into_iter()
            .filter(|k| k.starts_with(prefix))
            .collect())
    }

    fn list_etags(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<(String, String)>> {
        let objects = self.objects.lock().unwrap();
        let mut found: Vec<(String, String)> = objects
            .iter()
            .filter(|((b, k), _)| *b == bucket && k.starts_with(prefix))
            .map(|((_, k), o)| (k.clone(), o.etag.clone()))
            .collect();
        found.sort();
        Ok(found)
    }

    fn presign_put(
        &self,
        bucket: Bucket,
        key: &str,
        spec: &PutSpec,
        expires_in: u64,
        now: u64,
    ) -> S3Result<Presigned> {
        self.presigned
            .lock()
            .unwrap()
            .push((bucket, key.to_string(), spec.clone()));
        let mut headers = BTreeMap::new();
        headers.insert("Content-Length".to_string(), spec.size.to_string());
        headers.insert("x-amz-checksum-sha256".to_string(), spec.sha256_b64.clone());
        headers.insert("Content-Type".to_string(), spec.content_type.clone());
        if let Some(cache) = &spec.cache_control {
            headers.insert("Cache-Control".to_string(), cache.clone());
        }
        let bucket = match bucket {
            Bucket::Jars => "jars",
            Bucket::State => "state",
            Bucket::Site => "site",
        };
        Ok(Presigned {
            url: format!("https://{bucket}.s3.example/{key}?X-Amz-Expires={expires_in}"),
            headers,
            expires: rfc3339(now + expires_in),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_names() {
        assert_eq!(canonical_header("content-length"), "Content-Length");
        assert_eq!(canonical_header("cache-control"), "Cache-Control");
        assert_eq!(
            canonical_header("x-amz-checksum-sha256"),
            "x-amz-checksum-sha256"
        );
    }

    #[test]
    fn jar_file_names() {
        assert_eq!(jar_file_name("jd.MyRobot", "1.2"), "jd.MyRobot_1.2.jar");
        assert_eq!(jar_file_name("a.B$C", "1.0-beta+2"), "a.B$C_1.0-beta+2.jar");
        // A version is any printable ASCII but a comma: nothing may break the quoted header.
        assert_eq!(jar_file_name("a.B", "2 \"x\";/\\.y"), "a.B_2__x____.y.jar");
        assert_eq!(
            attachment("a.B_1.jar"),
            "attachment; filename=\"a.B_1.jar\""
        );
    }

    #[test]
    fn only_signed_headers_go_to_the_uploader() {
        let uri = "https://state-b.s3.eu-west-1.amazonaws.com/uploads/u/x.jar?X-Amz-Algorithm=AWS4-HMAC-SHA256\
                   &X-Amz-SignedHeaders=content-length%3Bcontent-type%3Bhost%3Bx-amz-checksum-sha256\
                   &X-Amz-Signature=abc";
        let headers = signed_headers(
            uri,
            [
                ("content-type", "application/java-archive"),
                ("x-amz-checksum-sha256", "c2hh"),
                (
                    "x-amzn-trace-id",
                    "Root=1-6af6688d-1bdb80890e776be7734e0203;Sampled=0",
                ),
                ("content-length", "15"),
            ]
            .into_iter(),
        );
        assert_eq!(
            headers.into_iter().collect::<Vec<_>>(),
            [
                ("Content-Length".to_string(), "15".to_string()),
                (
                    "Content-Type".to_string(),
                    "application/java-archive".to_string()
                ),
                ("x-amz-checksum-sha256".to_string(), "c2hh".to_string()),
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn presigned_puts_sign_length_and_checksum() {
        let config = aws_config::SdkConfig::builder()
            .region(aws_sdk_s3::config::Region::new("eu-west-1"))
            .credentials_provider(aws_sdk_s3::config::SharedCredentialsProvider::new(
                aws_sdk_s3::config::Credentials::new("AKIDEXAMPLE", "secret", None, None, "test"),
            ))
            .behavior_version(aws_config::BehaviorVersion::latest())
            .build();
        let objects = S3Objects::new(S3Objects::client(&config, false), "jars-b", "state-b");
        let spec = PutSpec {
            size: 3401,
            sha256_b64: sha256_b64(b"track"),
            content_type: TRACK_TYPE.to_string(),
            cache_control: Some(IMMUTABLE.to_string()),
        };
        let presigned = tokio::task::spawn_blocking(move || {
            objects.presign_put(
                Bucket::Jars,
                "rec/e1/1v1/a/b/a-0.track",
                &spec,
                3600,
                1_792_843_200,
            )
        })
        .await
        .unwrap()
        .unwrap();
        assert!(
            presigned
                .url
                .starts_with("https://jars-b.s3.eu-west-1.amazonaws.com/rec/e1/1v1/a/b/a-0.track?"),
            "{}",
            presigned.url
        );
        let url = url::Url::parse(&presigned.url).unwrap();
        let signed: String = url
            .query_pairs()
            .find(|(k, _)| k == "X-Amz-SignedHeaders")
            .map(|(_, v)| v.into_owned())
            .unwrap();
        let signed: Vec<&str> = signed.split(';').collect();
        for header in [
            "content-length",
            "x-amz-checksum-sha256",
            "content-type",
            "cache-control",
            "host",
        ] {
            assert!(signed.contains(&header), "{header} not in {signed:?}");
        }
        assert_eq!(presigned.headers["Content-Length"], "3401");
        assert_eq!(
            presigned.headers["x-amz-checksum-sha256"],
            sha256_b64(b"track")
        );
        assert_eq!(presigned.headers["Cache-Control"], IMMUTABLE);
        assert_eq!(presigned.expires, "2026-10-24T13:00:00Z");
        assert!(presigned.url.contains("X-Amz-Expires=3600"));
        for name in presigned.headers.keys() {
            let name = name.to_ascii_lowercase();
            assert!(signed.contains(&name.as_str()), "{name} is not signed");
        }
    }
}
