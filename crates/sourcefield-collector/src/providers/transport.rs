//! Origin-scoped public metadata reads with one deadline, work counter and buffer pool.

use std::{
    collections::BTreeMap,
    ops::Deref,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use reqwest::{
    Client, StatusCode, Url,
    header::{
        ACCEPT, AUTHORIZATION, CACHE_CONTROL, CONTENT_ENCODING, ETAG, HeaderMap, HeaderValue,
        IF_NONE_MATCH, VARY, WWW_AUTHENTICATE,
    },
};
use sourcefield_core::Provider;
use time::OffsetDateTime;
#[cfg(test)]
use time::format_description::well_known::Rfc3339;
use tokio::{
    sync::{Mutex as AsyncMutex, OwnedSemaphorePermit, Semaphore},
    time::{Instant, timeout_at},
};

use super::Failure;
use crate::{CollectorError, MAX_RESPONSE_BYTES, RetryPolicy, retry_delay};

mod ranges;
#[cfg(test)]
mod tests;

pub(super) const SIMPLE: &str = "application/vnd.pypi.simple.v1+json";

const ACTIVE_BYTES: usize = 3 * MAX_RESPONSE_BYTES;
const MAX_ATTEMPTS: usize = 4096;
const MAX_ENTRIES: usize = 512;
const HOST_LIMIT: usize = 4;
pub(super) const ACTIVE: usize = 8;
const RUN_LIMIT: Duration = Duration::from_secs(120);

// WHY: Keep at least three full unknown-length reads possible even when every retained
// representation is still borrowed. A permit follows the allocation to its final reader.
static RETAINED: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(MAX_RESPONSE_BYTES)));
static VALIDATORS: Mutex<BTreeMap<Key, Entry>> = Mutex::new(BTreeMap::new());

tokio::task_local! {
    static BUDGET: Arc<Budget>;
}

struct Budget {
    deadline: Instant,
    attempts: AtomicUsize,
}

impl Budget {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            deadline: Instant::now() + RUN_LIMIT,
            attempts: AtomicUsize::new(0),
        })
    }

    fn charge(&self) -> Result<(), Failure> {
        if Instant::now() >= self.deadline {
            return Err(Failure::Unavailable);
        }

        if self.attempts.fetch_add(1, Ordering::Relaxed) >= MAX_ATTEMPTS {
            return Err(Failure::Invalid);
        }

        Ok(())
    }

    fn check(&self) -> Result<(), CollectorError> {
        if self.attempts.load(Ordering::Relaxed) > MAX_ATTEMPTS {
            return Err(CollectorError::Response(
                "acquisition attempt limit exceeded".into(),
            ));
        }

        if Instant::now() >= self.deadline {
            return Err(CollectorError::Client);
        }

        Ok(())
    }
}

/// Apply a single monotonic deadline and outbound attempt cap to the combined live run.
/// The future includes legacy collection and publication acquisition, never promotion.
pub async fn within_acquisition_budget<F: Future>(future: F) -> Result<F::Output, CollectorError> {
    let budget = Budget::new();

    let output = timeout_at(budget.deadline, BUDGET.scope(budget.clone(), future))
        .await
        .map_err(|_| CollectorError::Client)?;

    // A caller may isolate transient errors, but exhausting the run invalidates the candidate.
    budget.check()?;
    Ok(output)
}

pub(crate) fn charge_legacy_attempt() -> Result<(), CollectorError> {
    BUDGET
        .try_with(|budget| budget.charge())
        .unwrap_or(Ok(()))
        .map_err(|_| CollectorError::Client)
}

struct Buffer {
    bytes: Vec<u8>,
    _capacity: OwnedSemaphorePermit,
}

/// A decode permit lives until the adapter has finished inspecting the borrowed bytes.
pub(super) struct Body {
    buffer: Arc<Buffer>,
    _decode: OwnedSemaphorePermit,
}

impl Deref for Body {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.buffer.bytes
    }
}

impl AsRef<[u8]> for Body {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    provider: Provider,
    authority: String,
    url: String,
    accept: Vec<u8>,
}

#[derive(Clone)]
struct Entry {
    body: Arc<Buffer>,
    etag: Option<HeaderValue>,
    valid_until: Option<OffsetDateTime>,
    revalidated: bool,
}

type SharedRead = Arc<AsyncMutex<Option<Result<Entry, Failure>>>>;

pub(super) struct Run {
    client: Client,
    refresh_at: String,
    github: Option<Result<HeaderValue, Failure>>,
    budget: Arc<Budget>,
    hosts: Mutex<BTreeMap<String, Arc<Semaphore>>>,
    requests: Semaphore,
    decodes: Arc<Semaphore>,
    buffers: Arc<Semaphore>,
    reads: Mutex<BTreeMap<Key, SharedRead>>,
    manifests: Mutex<(usize, usize)>,
    #[cfg(test)]
    fixture: Option<Mutex<Fixture>>,
}

impl Run {
    pub(super) fn new(
        refresh_at: String,
        github_token: Option<&str>,
    ) -> Result<Self, CollectorError> {
        let client = Client::builder()
            .user_agent(concat!(
                "sourcefield-profile/",
                env!("CARGO_PKG_VERSION"),
                " (+",
                env!("CARGO_PKG_REPOSITORY"),
                ")"
            ))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(8))
            .build()?;

        Ok(Self {
            client,
            refresh_at,
            github: github_token
                .filter(|value| !value.trim().is_empty())
                .map(bearer),
            budget: BUDGET
                .try_with(Arc::clone)
                .unwrap_or_else(|_| Budget::new()),
            hosts: Mutex::default(),
            requests: Semaphore::new(ACTIVE),
            decodes: Arc::new(Semaphore::new(4)),
            buffers: Arc::new(Semaphore::new(ACTIVE_BYTES)),
            reads: Mutex::default(),
            manifests: Mutex::default(),
            #[cfg(test)]
            fixture: None,
        })
    }

    pub(super) fn check(&self) -> Result<(), CollectorError> {
        self.budget.check()
    }

    fn host_gate(&self, host: &str) -> Result<Arc<Semaphore>, Failure> {
        let mut hosts = self.hosts.lock().map_err(|_| Failure::Invalid)?;

        Ok(hosts
            .entry(host.into())
            .or_insert_with(|| Arc::new(Semaphore::new(HOST_LIMIT)))
            .clone())
    }
}

/// Only the orchestrator supplies the provider and policy fingerprint.
pub(super) struct Transport {
    run: Arc<Run>,
    provider: Provider,
    authority: String,
    limits: Mutex<Option<OffsetDateTime>>,
    revalidated: AtomicBool,
    pending: Mutex<Vec<(Key, Entry)>>,
}

#[cfg(test)]
#[derive(Default)]
struct Fixture {
    responses: std::collections::VecDeque<(u16, HeaderMap, Vec<u8>)>,
    requests: Vec<String>,
    validators: Vec<Option<HeaderValue>>,
    authenticated: Vec<bool>,
    ranges: Vec<(Option<HeaderValue>, Option<HeaderValue>)>,
}

impl Transport {
    pub(super) fn new(run: Arc<Run>, provider: Provider, authority: String) -> Self {
        Self {
            run,
            provider,
            authority,
            limits: Mutex::default(),
            revalidated: AtomicBool::new(false),
            pending: Mutex::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(provider: Provider, responses: Vec<(u16, HeaderMap, Vec<u8>)>) -> Self {
        Self::fixture_with_token(provider, responses, None)
    }

    #[cfg(test)]
    fn fixture_with_token(
        provider: Provider,
        responses: Vec<(u16, HeaderMap, Vec<u8>)>,
        github_token: Option<&str>,
    ) -> Self {
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let mut run = Run::new(now, github_token).unwrap();

        run.fixture = Some(Mutex::new(Fixture {
            responses: responses.into(),
            ..Fixture::default()
        }));

        Self::new(
            Arc::new(run),
            provider,
            format!("fixture-{:?}", Instant::now()),
        )
    }

    #[cfg(test)]
    pub(super) fn requests(&self) -> Vec<String> {
        self.run
            .fixture
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .requests
            .clone()
    }

    #[cfg(test)]
    pub(super) fn test_run(&self) -> Arc<Run> {
        self.run.clone()
    }

    pub(super) fn revalidated(&self) -> bool {
        self.revalidated.load(Ordering::Relaxed)
    }

    pub(super) fn refresh_at(&self) -> &str {
        &self.run.refresh_at
    }

    pub(super) fn reserve_manifest(&self, size: usize) -> Result<(), Failure> {
        let mut totals = self.run.manifests.lock().map_err(|_| Failure::Invalid)?;

        if size > 1 << 20 || totals.0 >= 32 || size > MAX_RESPONSE_BYTES - totals.1 {
            return Err(Failure::Invalid);
        }

        totals.0 += 1;
        totals.1 += size;
        Ok(())
    }

    /// Keep the deadline typed so inventory and channel limits compare as instants.
    pub(super) fn fallback_until(&self) -> Option<OffsetDateTime> {
        self.limits
            .lock()
            .map(|limit| *limit)
            .unwrap_or_else(|_| Some(OffsetDateTime::now_utc()))
    }

    // WHY: A syntactically valid response is not evidence until the adapter has admitted
    // its identity, selection and authority. Failed selections must never seed validators.
    pub(super) fn finish(&self, admitted: bool) {
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };

        if admitted && let Ok(mut cache) = VALIDATORS.lock() {
            for (key, entry) in pending.drain(..) {
                if cache.len() >= MAX_ENTRIES {
                    cache.pop_first();
                }

                cache.insert(key, entry);
            }
        }

        pending.clear();
    }

    pub(super) async fn get(&self, url: &str) -> Result<Body, Failure> {
        self.get_with(url, HeaderMap::new()).await
    }

    /// npm can deny an anonymous scoped tag lookup even when the package is absent.
    /// Only the npm adapter can reconcile that response with the package document.
    pub(super) async fn npm_tags(&self, url: &str) -> Result<Option<Body>, Failure> {
        match self.read(url, HeaderMap::new(), false, false).await {
            Ok((_, body)) => Ok(Some(body)),
            Err(Failure::ScopedTagsDenied) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn get_with(&self, url: &str, headers: HeaderMap) -> Result<Body, Failure> {
        match self.read(url, headers, false, false).await {
            Ok((_, body)) => Ok(body),
            Err(Failure::ScopedTagsDenied) => Err(Failure::Invalid),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn json(&self, url: &str) -> Result<serde_json::Value, Failure> {
        serde_json::from_slice(&self.get(url).await?).map_err(|_| Failure::Invalid)
    }

    pub(super) async fn json_fresh(&self, url: &str) -> Result<serde_json::Value, Failure> {
        let (_, body) = self.read(url, HeaderMap::new(), false, true).await?;

        serde_json::from_slice(&body).map_err(|_| Failure::Invalid)
    }

    /// Public GitHub visibility is implicit for anonymous reads. A token can also
    /// return private data, so verify a stable repository before and after each read set.
    pub(super) async fn authenticated_identity(
        &self,
        repository: &str,
    ) -> Result<Option<u64>, Failure> {
        if self.run.github.is_none() {
            return Ok(None);
        }

        let url = format!("https://api.github.com/repos/{repository}");
        let record = self.json_fresh(&url).await?;

        super::repository_id(&record, repository).map(Some)
    }

    /// Check again after collecting restricted metadata, before its public admission.
    pub(super) async fn confirm_repository(
        &self,
        repository: &str,
        expected: u64,
    ) -> Result<(), Failure> {
        if let Some(actual) = self.authenticated_identity(repository).await?
            && actual != expected
        {
            return Err(Failure::Invalid);
        }

        Ok(())
    }

    pub(super) async fn registry(
        &self,
        url: &str,
        headers: HeaderMap,
    ) -> Result<(HeaderMap, Body), Failure> {
        self.read(url, headers, true, true).await
    }

    async fn read(
        &self,
        url: &str,
        headers: HeaderMap,
        registry: bool,
        fresh: bool,
    ) -> Result<(HeaderMap, Body), Failure> {
        let url = Url::parse(url).map_err(|_| Failure::Invalid)?;
        let host = url.host_str().ok_or(Failure::Invalid)?;

        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !approved(self.provider, host)
            || headers.keys().any(|key| {
                key != ACCEPT && !(key == AUTHORIZATION && registry && registry_host(host))
            })
            || (registry && !registry_host(host))
        {
            return Err(Failure::Invalid);
        }

        // Authorization is attached only after validating the exact HTTPS origin. A token
        // changes visibility, so its responses must never share anonymous validators.
        let mut headers = headers;
        let github = self
            .run
            .github
            .as_ref()
            .filter(|_| host == "api.github.com");
        if let Some(value) = github {
            if !url.path().starts_with("/repos/") && !url.path().starts_with("/users/") {
                return Err(Failure::Invalid);
            }

            headers.insert(AUTHORIZATION, value.clone()?);
        }

        // Credentials, challenges and anonymous registry tokens never enter a cache key.
        let token = host == "auth.docker.io" || host == "ghcr.io" && url.path() == "/token";
        let key = (!fresh && !token && github.is_none()).then(|| Key {
            provider: self.provider,
            authority: self.authority.clone(),
            url: url.to_string(),
            accept: headers
                .get(ACCEPT)
                .map_or_else(Vec::new, |value| value.as_bytes().to_vec()),
        });

        let deadline = self
            .run
            .budget
            .deadline
            .min(Instant::now() + RetryPolicy::default().budget);

        timeout_at(deadline, async {
            let (response_headers, entry) = match key {
                Some(key) => (
                    HeaderMap::new(),
                    self.shared(key, &url, headers, deadline).await?,
                ),
                None => {
                    self.exchange(&url, headers, None, deadline, registry)
                        .await?
                }
            };

            if entry.revalidated {
                self.revalidated.store(true, Ordering::Relaxed);
            }

            if !token && let Some(bound) = entry.valid_until {
                let mut limits = self.limits.lock().map_err(|_| Failure::Invalid)?;
                *limits = Some(limits.map_or(bound, |prior| prior.min(bound)));
            }

            let body = Body {
                buffer: entry.body,
                _decode: self
                    .run
                    .decodes
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| Failure::Invalid)?,
            };

            Ok((response_headers, body))
        })
        .await
        .map_err(|_| Failure::Unavailable)?
    }

    async fn shared(
        &self,
        key: Key,
        url: &Url,
        headers: HeaderMap,
        deadline: Instant,
    ) -> Result<Entry, Failure> {
        let slot = {
            let mut reads = self.run.reads.lock().map_err(|_| Failure::Invalid)?;

            reads.entry(key.clone()).or_default().clone()
        };

        let mut slot = slot.lock().await;

        if let Some(result) = slot.as_ref() {
            return result.clone();
        }

        let saved = VALIDATORS
            .lock()
            .map_err(|_| Failure::Invalid)?
            .remove(&key);
        let result = self.exchange(url, headers, saved, deadline, false).await;

        match result {
            Ok((_, entry)) => {
                if Arc::ptr_eq(entry.body._capacity.semaphore(), &RETAINED) {
                    if entry.etag.is_some() {
                        self.pending
                            .lock()
                            .map_err(|_| Failure::Invalid)?
                            .push((key, entry.clone()));
                    }

                    *slot = Some(Ok(entry.clone()));
                }

                Ok(entry)
            }
            Err(error) => {
                *slot = Some(Err(error));
                Err(error)
            }
        }
    }

    async fn exchange(
        &self,
        url: &Url,
        mut headers: HeaderMap,
        mut saved: Option<Entry>,
        deadline: Instant,
        registry: bool,
    ) -> Result<(HeaderMap, Entry), Failure> {
        let policy = RetryPolicy::default();
        let host = self
            .run
            .host_gate(url.host_str().ok_or(Failure::Invalid)?)?;
        let mut retried_unconditional = false;

        let ranged = self.provider == Provider::PyPi && ranges::start(url, &mut headers);
        let mut partial = None;
        let mut attempt = 0;

        loop {
            // Reserve both slots until the last byte. Otherwise every slot could be
            // occupied by a reader waiting for the current project's buffer.
            let (origin, global, mut project) = match partial.take() {
                Some((origin, global, project)) => (origin, global, Some(project)),
                None => (
                    host.acquire().await.map_err(|_| Failure::Invalid)?,
                    self.run
                        .requests
                        .acquire()
                        .await
                        .map_err(|_| Failure::Invalid)?,
                    None,
                ),
            };

            let mut request = self.run.client.get(url.clone()).headers(headers.clone());

            if let Some(tag) = saved.as_ref().and_then(|entry| entry.etag.as_ref()) {
                request = request.header(IF_NONE_MATCH, tag);
            }

            self.run.budget.charge()?;

            let result = self.send(url, request, deadline).await;
            let backoff = policy.initial_delay.saturating_mul(1 << attempt);
            let delay = match result {
                Err(Failure::Unavailable) => backoff,
                Err(error) => return Err(error),
                Ok(reply) => {
                    let status = reply.status();
                    let fields = reply.headers();

                    match status {
                        StatusCode::PARTIAL_CONTENT if ranged => {
                            let mut current = match project.take() {
                                Some(project) => project,
                                None => ranges::Project::reserve(&self.run, fields).await?,
                            };

                            let cacheable = supported_variance(fields);

                            match current.append(reply).await {
                                Ok(()) if current.more(&mut headers) => {
                                    partial = Some((origin, global, current));
                                    saved = None;
                                    attempt = 0;
                                    continue;
                                }
                                Ok(()) => {
                                    return Ok((HeaderMap::new(), current.finish(cacheable)));
                                }
                                Err(Failure::Unavailable) => {
                                    // Only a completed prefix needs a pinned representation and
                                    // reservation. A failed initial read can restart from zero.
                                    project = current.has_prefix().then_some(current);
                                    backoff
                                }
                                Err(error) => return Err(error),
                            }
                        }
                        // A changed If-Range validator can yield a fresh 200 response.
                        // Never treat it or a 304 as the tail of the previous revision.
                        StatusCode::OK
                        | StatusCode::NOT_MODIFIED
                        | StatusCode::NOT_FOUND
                        | StatusCode::GONE
                            if project.is_some() =>
                        {
                            return Err(Failure::Invalid);
                        }
                        StatusCode::OK => {
                            if ranged && fields.contains_key(reqwest::header::CONTENT_RANGE) {
                                return Err(Failure::Invalid);
                            }

                            let mut exposed = HeaderMap::new();

                            for name in ["docker-content-digest", "content-type"] {
                                for value in fields.get_all(name) {
                                    exposed.append(name, value.clone());
                                }
                            }

                            let authenticated = headers.contains_key(AUTHORIZATION);
                            let scope = EvidenceScope::for_request(url, authenticated);

                            match self.decode(reply, !registry && !authenticated, scope).await {
                                Ok(entry) => return Ok((exposed, entry)),
                                Err(Failure::Unavailable) => backoff,
                                Err(error) => return Err(error),
                            }
                        }
                        StatusCode::UNAUTHORIZED
                            if self.provider == Provider::Npm
                                && !headers.contains_key(AUTHORIZATION)
                                && scoped_tag_request(url) =>
                        {
                            return Err(Failure::ScopedTagsDenied);
                        }
                        StatusCode::UNAUTHORIZED
                            if registry && !headers.contains_key(AUTHORIZATION) =>
                        {
                            let mut exposed = HeaderMap::new();
                            for value in fields.get_all(WWW_AUTHENTICATE) {
                                exposed.append(WWW_AUTHENTICATE, value.clone());
                            }

                            if exposed.is_empty() {
                                return Err(Failure::Invalid);
                            }

                            return Ok((exposed, self.empty().await?));
                        }
                        StatusCode::NOT_MODIFIED => {
                            // RFC 9111 section 4.3.4. Never turn an unmatched bodyless
                            // response into evidence. One unconditional attempt may remain.
                            if let Some(mut entry) = saved.take()
                                && entry
                                    .etag
                                    .as_ref()
                                    .is_some_and(|tag| fields.get(ETAG) == Some(tag))
                                && supported_variance(fields)
                                && EvidenceScope::Standard.expiry(fields).is_none()
                            {
                                entry.revalidated = true;
                                return Ok((HeaderMap::new(), entry));
                            }

                            if retried_unconditional || attempt + 1 == policy.attempts {
                                return Err(Failure::Invalid);
                            }

                            retried_unconditional = true;
                            attempt += 1;
                            continue;
                        }
                        StatusCode::NOT_FOUND => return Err(Failure::Missing),
                        StatusCode::GONE => return Err(Failure::Withdrawn),
                        _ => {
                            let throttle = url.host_str() == Some("api.github.com")
                                && crate::github_throttle(status, fields);

                            if !throttle
                                && !matches!(status.as_u16(), 408 | 429 | 500 | 502 | 503 | 504)
                            {
                                return Err(Failure::Invalid);
                            }

                            retry_delay(status, fields, backoff).ok_or(Failure::Unavailable)?
                        }
                    }
                }
            };

            if let Some(project) = project {
                partial = Some((origin, global, project));
            } else {
                drop(global);
                drop(origin);
            }

            if attempt + 1 >= policy.attempts
                || delay >= deadline.saturating_duration_since(Instant::now())
            {
                return Err(Failure::Unavailable);
            }

            attempt += 1;
            tokio::time::sleep(delay).await;
        }
    }

    async fn send(
        &self,
        url: &Url,
        request: reqwest::RequestBuilder,
        deadline: Instant,
    ) -> Result<Reply, Failure> {
        #[cfg(test)]
        if let Some(fixture) = &self.run.fixture {
            let (code, fields, body) = {
                let mut fixture = fixture.lock().map_err(|_| Failure::Invalid)?;
                fixture.requests.push(url.to_string());
                let sent = request.build().map_err(|_| Failure::Invalid)?;
                fixture
                    .validators
                    .push(sent.headers().get(IF_NONE_MATCH).cloned());
                fixture.ranges.push((
                    sent.headers().get("range").cloned(),
                    sent.headers().get("if-range").cloned(),
                ));

                let authorization = sent.headers().get(AUTHORIZATION);
                if let Some(Ok(expected)) = &self.run.github
                    && let Some(actual) = authorization
                {
                    assert!(actual == expected && actual.is_sensitive());
                }

                fixture.authenticated.push(authorization.is_some());
                fixture.responses.pop_front().ok_or(Failure::Invalid)?
            };

            if code == 0 {
                return std::future::pending().await;
            }

            return Ok(Reply::Mock(
                StatusCode::from_u16(code).map_err(|_| Failure::Invalid)?,
                fields,
                body,
            ));
        }

        let request = request.timeout(deadline.saturating_duration_since(Instant::now()));
        let response = request.send().await.map_err(transport_failure)?;

        if response.url() != url {
            return Err(Failure::Invalid);
        }

        Ok(Reply::Http(response))
    }

    async fn empty(&self) -> Result<Entry, Failure> {
        let permit = self
            .run
            .buffers
            .clone()
            .acquire_many_owned(0)
            .await
            .map_err(|_| Failure::Invalid)?;

        Ok(Entry {
            body: Arc::new(Buffer {
                bytes: Vec::new(),
                _capacity: permit,
            }),
            etag: None,
            valid_until: None,
            revalidated: false,
        })
    }

    async fn decode(
        &self,
        reply: Reply,
        retain: bool,
        scope: EvidenceScope,
    ) -> Result<Entry, Failure> {
        let fields = reply.headers();

        if fields
            .get_all(CONTENT_ENCODING)
            .iter()
            .any(|value| value != "identity")
        {
            return Err(Failure::Invalid);
        }

        // An exception for normalized facts must never admit a restricted HTTP body.
        let restriction = EvidenceScope::Standard.expiry(fields);
        let retain = retain && restriction.is_none() && supported_variance(fields);
        let valid_until = match (scope, restriction) {
            (EvidenceScope::Standard, _) | (_, None) => restriction,
            _ => scope.expiry(fields),
        };

        let etag = fields
            .get(ETAG)
            .filter(|tag| {
                tag.len() <= 256
                    && tag.as_bytes().starts_with(b"\"")
                    && tag.as_bytes().ends_with(b"\"")
            })
            .cloned();

        let maximum = reply.length()?.unwrap_or(MAX_RESPONSE_BYTES);

        if maximum > MAX_RESPONSE_BYTES {
            return Err(Failure::Invalid);
        }

        let permit = self
            .run
            .buffers
            .clone()
            .acquire_many_owned(maximum as u32)
            .await
            .map_err(|_| Failure::Invalid)?;
        let bytes = reply.read(maximum).await?;
        let capacity = bytes.capacity();

        if capacity > maximum {
            return Err(Failure::Invalid);
        }

        // A retained allocation replaces its live reservation, never waits for a new one.
        let permit = if retain {
            RETAINED
                .clone()
                .try_acquire_many_owned(capacity as u32)
                .unwrap_or(permit)
        } else {
            permit
        };

        Ok(Entry {
            body: Arc::new(Buffer {
                bytes,
                _capacity: permit,
            }),
            etag,
            valid_until,
            revalidated: false,
        })
    }
}

/// Identify broken connections without treating protocol or construction errors as outages.
pub(crate) fn transient(error: &reqwest::Error) -> bool {
    use std::error::Error;

    if error.is_builder() {
        return false;
    }

    retryable_causes(error.source(), error.is_connect() || error.is_timeout())
}

/// Inspect typed errors instead of matching version-specific diagnostics.
fn retryable_causes(
    mut cause: Option<&(dyn std::error::Error + 'static)>,
    mut interrupted: bool,
) -> bool {
    use std::io::ErrorKind;

    while let Some(source) = cause {
        if let Some(http) = source.downcast_ref::<hyper::Error>() {
            if http.is_parse() || http.is_user() {
                return false;
            }

            // A socket closed before dispatch can surface only as a canceled request.
            // Keep walking: nested framing errors take precedence over a disconnect.
            interrupted |= http.is_canceled()
                || http.is_incomplete_message()
                || http.is_closed()
                || http.is_timeout();
        }

        if let Some(io) = source.downcast_ref::<std::io::Error>() {
            match io.kind() {
                ErrorKind::InvalidData | ErrorKind::InvalidInput => return false,
                ErrorKind::UnexpectedEof
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::TimedOut => interrupted = true,
                _ => (),
            }
        }

        cause = source.source();
    }

    interrupted
}

/// Apply the same fallback eligibility on either side of the response headers.
fn transport_failure(error: reqwest::Error) -> Failure {
    if transient(&error) {
        Failure::Unavailable
    } else {
        Failure::Invalid
    }
}

enum Reply {
    Http(reqwest::Response),
    #[cfg(test)]
    Mock(StatusCode, HeaderMap, Vec<u8>),
}

impl Reply {
    fn status(&self) -> StatusCode {
        match self {
            Self::Http(response) => response.status(),
            #[cfg(test)]
            Self::Mock(code, ..) => *code,
        }
    }

    fn headers(&self) -> &HeaderMap {
        match self {
            Self::Http(response) => response.headers(),
            #[cfg(test)]
            Self::Mock(_, fields, _) => fields,
        }
    }

    fn length(&self) -> Result<Option<usize>, Failure> {
        match self {
            Self::Http(response) => response
                .content_length()
                .map(|length| usize::try_from(length).map_err(|_| Failure::Invalid))
                .transpose(),
            #[cfg(test)]
            Self::Mock(_, _, bytes) => Ok(Some(bytes.len())),
        }
    }

    async fn read(self, maximum: usize) -> Result<Vec<u8>, Failure> {
        let known = self.length()?.is_some();
        let mut bytes = Vec::with_capacity(if known { maximum } else { 0 });

        self.append(&mut bytes, maximum).await?;

        // Keep small chunked documents from monopolizing the validator pool.
        if !known {
            bytes.shrink_to_fit();
        }

        Ok(bytes)
    }

    /// Append directly to the reserved allocation, even across response boundaries.
    async fn append(self, bytes: &mut Vec<u8>, limit: usize) -> Result<(), Failure> {
        match self {
            Self::Http(mut response) => {
                while let Some(chunk) = response.chunk().await.map_err(transport_failure)? {
                    if chunk.len() > limit - bytes.len() {
                        return Err(Failure::Invalid);
                    }

                    if bytes.len() + chunk.len() > bytes.capacity() {
                        let needed = (bytes.len() + chunk.len()).next_power_of_two().min(limit);
                        bytes.reserve_exact(needed - bytes.len());
                    }

                    bytes.extend_from_slice(&chunk);
                }
            }
            #[cfg(test)]
            Self::Mock(_, _, part) => {
                if part.len() > limit - bytes.len() {
                    return Err(Failure::Invalid);
                }

                bytes.extend_from_slice(&part);
            }
        }

        Ok(())
    }
}

/// The validator key includes Accept. Other permitted request fields remain constant.
fn supported_variance(fields: &HeaderMap) -> bool {
    fields.get_all(VARY).iter().all(|value| {
        value.to_str().is_ok_and(|text| {
            text.split(',').all(|field| {
                ["accept", "accept-encoding", "user-agent"]
                    .iter()
                    .any(|expected| field.trim().eq_ignore_ascii_case(expected))
            })
        })
    })
}

/// Distinguish the cacheability of the HTTP representation from the lifetime of
/// independently admitted public facts (RFC 9111 sections 5.2.2.7 and 6).
#[derive(Clone, Copy)]
enum EvidenceScope {
    Standard,
    AuthenticatedGitHub,
    NuGetServiceIndex,
}

impl EvidenceScope {
    fn for_request(url: &Url, authenticated: bool) -> Self {
        if authenticated && url.host_str() == Some("api.github.com") {
            return Self::AuthenticatedGitHub;
        }

        if url.as_str() == crate::NUGET_INDEX {
            return Self::NuGetServiceIndex;
        }

        Self::Standard
    }

    /// HTTP max-age alone never dates an observation. A prohibition on one
    /// required response is sufficient to block recovery of the whole result.
    fn expiry(self, fields: &HeaderMap) -> Option<OffsetDateTime> {
        let restricted = fields
            .get_all(CACHE_CONTROL)
            .iter()
            .flat_map(|value| value.to_str().unwrap_or("no-store").split(','))
            .any(|field| self.restricts(field.trim()));

        restricted.then(OffsetDateTime::now_utc)
    }

    fn restricts(self, directive: &str) -> bool {
        // GitHub marks authenticated representations private even for public releases.
        // Adapters still verify repository visibility or anonymous GHCR admission.
        if matches!(self, Self::AuthenticatedGitHub) && directive.eq_ignore_ascii_case("private") {
            return false;
        }

        // The fixed service index only locates a separately allowlisted search endpoint.
        // Its revalidation requirement cannot expire the search result itself.
        if matches!(self, Self::NuGetServiceIndex)
            && directive.eq_ignore_ascii_case("must-revalidate")
        {
            return false;
        }

        let name = directive
            .split_once('=')
            .map_or(directive, |(key, _)| key)
            .trim();

        ["no-store", "no-cache", "private", "must-revalidate"]
            .iter()
            .any(|rule| name.eq_ignore_ascii_case(rule))
    }
}

/// Keep credentials out of debugging output and fail only matching API requests
/// when the supplied credential cannot be represented as a valid bearer token.
fn bearer(token: &str) -> Result<HeaderValue, Failure> {
    if !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(Failure::Invalid);
    }

    let mut value =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Failure::Invalid)?;
    value.set_sensitive(true);

    Ok(value)
}

/// Restrict the denial diagnostic to the registry route generated by the npm adapter.
fn scoped_tag_request(url: &Url) -> bool {
    if url.host_str() != Some("registry.npmjs.org") || url.query().is_some() {
        return false;
    }

    let Some(package) = url
        .path()
        .strip_prefix("/-/package/")
        .and_then(|path| path.strip_suffix("/dist-tags"))
    else {
        return false;
    };

    package.starts_with('@')
        && package.contains("%2f")
        && Provider::Npm
            .canonical(&package.replace("%2f", "/"))
            .is_some()
}

fn registry_host(host: &str) -> bool {
    matches!(host, "ghcr.io" | "registry-1.docker.io")
}

fn approved(provider: Provider, host: &str) -> bool {
    match provider {
        Provider::NuGet => matches!(
            host,
            "api.nuget.org" | "azuresearch-usnc.nuget.org" | "azuresearch-ussc.nuget.org"
        ),
        Provider::Npm => matches!(
            host,
            "registry.npmjs.org" | "api.github.com" | "raw.githubusercontent.com"
        ),
        Provider::CratesIo => matches!(host, "index.crates.io" | "crates.io"),
        Provider::PyPi => host == "pypi.org",
        Provider::GoModules => host == "proxy.golang.org",
        Provider::Packagist => host == "repo.packagist.org",
        Provider::Hex => host == "hex.pm",
        Provider::Opam | Provider::WinGet | Provider::VsCodeMarketplace => {
            matches!(host, "api.github.com" | "raw.githubusercontent.com")
        }
        Provider::LuaRocks => host == "luarocks.org",
        Provider::MavenCentral => matches!(host, "repo.maven.apache.org" | "search.maven.org"),
        Provider::GitHubReleases => host == "api.github.com",
        Provider::GitHubContainerRegistry => matches!(host, "ghcr.io" | "api.github.com"),
        Provider::DockerHub => matches!(host, "registry-1.docker.io" | "auth.docker.io"),
        Provider::OpenVsx => host == "open-vsx.org",
        Provider::Homebrew => host == "formulae.brew.sh",
        Provider::McpRegistry => host == "registry.modelcontextprotocol.io",
    }
}
