//! Bounded reads of PyPI Simple project indexes, following RFC 9110 section 15.3.7.3.

use super::*;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, CONTENT_TYPE, IF_RANGE, RANGE};

/// Only request ranges for the canonical project API. Never forward authored headers.
pub(super) fn start(url: &Url, headers: &mut HeaderMap) -> bool {
    if url.host_str() != Some("pypi.org")
        || !url.path().starts_with("/simple/")
        || headers.get(ACCEPT).is_none_or(|value| value != SIMPLE)
    {
        return false;
    }

    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    headers.insert(RANGE, range(0, MAX_RESPONSE_BYTES));

    true
}

fn range(start: usize, limit: usize) -> HeaderValue {
    let end = limit.min(start + MAX_RESPONSE_BYTES) - 1;

    HeaderValue::from_str(&format!("bytes={start}-{end}")).expect("decimal byte offsets")
}

/// One reservation covers the entire index. Never hold partial allocations while
/// waiting for additional capacity, even when several large projects run together.
pub(super) struct Project {
    buffer: Buffer,
    total: usize,
    validator: HeaderValue,
    valid_until: Option<OffsetDateTime>,
}

impl Project {
    pub(super) async fn reserve(run: &Run, fields: &HeaderMap) -> Result<Self, Failure> {
        let (_, total) = bounds(fields)?;
        let validator = single(fields, ETAG)?;
        let bytes = validator.as_bytes();

        if total == 0
            || total > ACTIVE_BYTES
            || !(2..=256).contains(&bytes.len())
            || bytes[0] != b'"'
            || bytes[bytes.len() - 1] != b'"'
            || bytes[1..bytes.len() - 1]
                .iter()
                .any(|b| matches!(b, 0..=32 | b'"' | 127))
        {
            return Err(Failure::Invalid);
        }

        let permit = run
            .buffers
            .clone()
            .acquire_many_owned(total as u32)
            .await
            .map_err(|_| Failure::Invalid)?;

        Ok(Self {
            buffer: Buffer {
                bytes: Vec::with_capacity(total),
                _capacity: permit,
            },
            total,
            validator: validator.clone(),
            valid_until: None,
        })
    }

    /// Retain the strictest evidence deadline. Even a single restricted part
    /// prevents fallback, and no incomplete representation can seed a validator.
    pub(super) async fn append(&mut self, reply: Reply) -> Result<(), Failure> {
        let fields = reply.headers();
        let start = self.buffer.bytes.len();
        let limit = self.total.min(start + MAX_RESPONSE_BYTES);
        let (interval, total) = bounds(fields)?;

        if total != self.total
            || interval != format!("{start}-{}", limit - 1)
            || single(fields, ETAG)? != self.validator
            || single(fields, CONTENT_TYPE)? != SIMPLE
            || fields
                .get_all(CONTENT_ENCODING)
                .iter()
                .any(|v| v != "identity")
            || reply.length()?.is_some_and(|size| size != limit - start)
        {
            return Err(Failure::Invalid);
        }

        if let Some(bound) = EvidenceScope::Standard.expiry(fields) {
            self.valid_until = Some(self.valid_until.map_or(bound, |prior| prior.min(bound)));
        }

        if let Err(error) = reply.append(&mut self.buffer.bytes, limit).await {
            // A retry must reuse the exact Range and If-Range pair. Retain the
            // validated prefix without treating bytes from this failed read as data.
            self.buffer.bytes.truncate(start);

            return Err(error);
        }

        if self.buffer.bytes.len() != limit {
            return Err(Failure::Invalid);
        }

        Ok(())
    }

    /// Only completed ranges may bind the next attempt to this validator.
    pub(super) fn has_prefix(&self) -> bool {
        !self.buffer.bytes.is_empty()
    }

    pub(super) fn more(&self, headers: &mut HeaderMap) -> bool {
        let next = self.buffer.bytes.len();

        if next == self.total {
            return false;
        }

        headers.insert(RANGE, range(next, self.total));
        headers.insert(IF_RANGE, self.validator.clone());

        true
    }

    pub(super) fn finish(self, cacheable: bool) -> Entry {
        // Only a complete single-response representation can fit in the retained pool.
        let mut buffer = self.buffer;

        if self.valid_until.is_none()
            && cacheable
            && let Ok(permit) = RETAINED.clone().try_acquire_many_owned(self.total as u32)
        {
            buffer._capacity = permit;
        }

        Entry {
            body: Arc::new(buffer),
            etag: Some(self.validator),
            valid_until: self.valid_until,
            revalidated: false,
        }
    }
}

fn single(fields: &HeaderMap, key: reqwest::header::HeaderName) -> Result<&HeaderValue, Failure> {
    let mut values = fields.get_all(key).iter();
    let value = values.next().ok_or(Failure::Invalid)?;

    if values.next().is_some() {
        return Err(Failure::Invalid);
    }

    Ok(value)
}

fn bounds(fields: &HeaderMap) -> Result<(&str, usize), Failure> {
    let (interval, total) = single(fields, CONTENT_RANGE)?
        .to_str()
        .ok()
        .and_then(|value| value.strip_prefix("bytes "))
        .and_then(|value| value.split_once('/'))
        .ok_or(Failure::Invalid)?;

    if !total.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Failure::Invalid);
    }

    Ok((interval, total.parse().map_err(|_| Failure::Invalid)?))
}
