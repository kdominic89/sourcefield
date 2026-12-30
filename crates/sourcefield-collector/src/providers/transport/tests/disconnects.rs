//! Exercise real HTTP framing. The in-memory transport cannot signal socket EOF.

use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    pin::Pin,
    task::Poll,
};

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
const SHORT: &str = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nx";

/// A single timed exchange with a fixed, bounded response script.
struct Probe {
    result: Result<Vec<u8>, Failure>,
    requests: Vec<String>,
    charged: usize,
    capacity: usize,
}

/// Read every header before closing the socket so the client sees response EOF
/// instead of a race between writing the request and a connection reset.
async fn probe(provider: Provider, replies: Vec<Vec<u8>>) -> Probe {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        let mut requests = Vec::new();

        for reply in replies {
            let Some(mut stream) = crate::tests::accept_fixture(&listener) else {
                break;
            };

            let mut reader = BufReader::new(&stream);
            let mut text = String::new();

            while !text.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut text).unwrap() > 0);
            }

            requests.push(text.to_ascii_lowercase());
            stream.write_all(&reply).unwrap();
        }

        requests
    });

    let mut run = Run::new(String::new(), None).unwrap();

    // The production range guard requires the PyPI host. Force that host
    // onto this listener and ignore ambient proxies, even on hosted CI.
    run.client = Client::builder()
        .no_proxy()
        .resolve("pypi.org", address)
        .retry(reqwest::retry::never())
        .build()
        .unwrap();

    let ctx = Transport::new(Arc::new(run), provider, "loopback".into());
    let mut headers = HeaderMap::new();

    let endpoint = if provider == Provider::PyPi {
        headers.insert(ACCEPT, HeaderValue::from_static(SIMPLE));
        format!("http://pypi.org:{}/simple/example/", address.port())
    } else {
        format!("http://{address}/")
    };

    let url = Url::parse(&endpoint).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    let response = timeout_at(deadline, ctx.exchange(&url, headers, None, deadline, false))
        .await
        .expect("bounded loopback exchange");

    Probe {
        result: response.map(|(_, entry)| {
            Arc::into_inner(entry.body)
                .expect("fixture has sole ownership")
                .bytes
        }),
        requests: worker.join().unwrap(),
        charged: ctx.run.budget.attempts.load(Ordering::Relaxed),
        capacity: ctx.run.buffers.available_permits(),
    }
}

#[tokio::test]
async fn retries_when_the_server_closes_before_headers() {
    // Arrange
    let replies = vec![vec![], OK.into()];

    // Act
    let outcome = probe(Provider::Npm, replies).await;

    // Assert
    assert_eq!(outcome.result.unwrap(), b"ok");
    assert_eq!(outcome.requests.len(), 2);
    assert_eq!(outcome.charged, 2);
}

#[tokio::test]
async fn retries_with_an_empty_buffer_when_the_body_is_truncated() {
    // Arrange
    let replies = vec![SHORT.into(), OK.into()];

    // Act
    let outcome = probe(Provider::Npm, replies).await;

    // Assert
    assert_eq!(outcome.result.unwrap(), b"ok");
    assert_eq!(outcome.charged, 2);
    assert_eq!(outcome.capacity, ACTIVE_BYTES);
}

#[tokio::test]
async fn mixed_disconnects_share_one_retry_budget() {
    // Arrange
    let replies = vec![vec![], SHORT.into(), vec![]];

    // Act
    let outcome = probe(Provider::Npm, replies).await;

    // Assert
    assert_eq!(outcome.result, Err(Failure::Unavailable));
    assert_eq!(outcome.requests.len(), 3);
    assert_eq!(outcome.charged, 3);
    assert_eq!(outcome.capacity, ACTIVE_BYTES);
}

#[tokio::test]
async fn malformed_headers_do_not_allow_retry_or_fallback() {
    // Arrange
    let malformed = b"HTTP/1.1 200 OK\r\nInvalid Header\r\n\r\n";

    // Act
    let outcome = probe(Provider::Npm, vec![malformed.to_vec()]).await;

    // Assert
    assert_eq!(outcome.result, Err(Failure::Invalid));
    assert_eq!(outcome.charged, 1);
}

#[tokio::test]
async fn malformed_chunk_framing_does_not_allow_retry_or_fallback() {
    // Arrange
    let malformed = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nQ\r\nabc\r\n";

    // Act
    let outcome = probe(Provider::Npm, vec![malformed.to_vec()]).await;

    // Assert
    assert_eq!(outcome.result, Err(Failure::Invalid));
    assert_eq!(outcome.charged, 1);
}

#[tokio::test]
async fn request_construction_error_does_not_allow_fallback() {
    // Arrange
    let run = Run::new(String::new(), None).unwrap();
    let ctx = Transport::new(Arc::new(run), Provider::Npm, "builder".into());
    let url = Url::parse("http://127.0.0.1/").unwrap();
    let request = ctx.run.client.get(url.clone()).header("x-test", "a\nb");
    let deadline = Instant::now() + Duration::from_secs(1);

    // Act
    let result = ctx.send(&url, request, deadline).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

/// Declare the complete range even when the server closes after one byte.
fn partial(start: usize, length: usize, total: usize, tag: &str, body: &[u8]) -> Vec<u8> {
    let end = start + length - 1;
    let fields = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Length: {length}\r\n\
         Content-Range: bytes {start}-{end}/{total}\r\nContent-Type: {SIMPLE}\r\n\
         ETag: \"{tag}\"\r\nConnection: close\r\n\r\n"
    );

    [fields.as_bytes(), body].concat()
}

#[tokio::test]
async fn retries_an_interrupted_first_range_from_the_beginning() {
    // Arrange
    let replies = vec![
        partial(0, 2, 2, "one", b"x"),
        partial(0, 2, 2, "one", b"{}"),
    ];

    // Act
    let outcome = probe(Provider::PyPi, replies).await;

    // Assert
    assert_eq!(outcome.result.unwrap(), b"{}");
    assert_eq!(outcome.requests[0], outcome.requests[1]);
    assert_eq!(outcome.charged, 2);
}

/// Complete the first range, interrupt the next, then offer a replacement tail.
fn interrupted_tail(tag: &str) -> Vec<Vec<u8>> {
    let size = MAX_RESPONSE_BYTES;
    let total = size + 2;
    let mut prefix = partial(0, size, total, "one", b"");

    prefix.resize(prefix.len() + size, b' ');

    vec![
        prefix,
        partial(size, 2, total, "one", b"x"),
        partial(size, 2, total, tag, b"{}"),
    ]
}

#[tokio::test]
async fn retries_only_the_interrupted_tail_with_its_validator() {
    // Arrange
    let size = MAX_RESPONSE_BYTES;
    let total = size + 2;
    let replies = interrupted_tail("one");

    // Act
    let outcome = probe(Provider::PyPi, replies).await;

    // Assert
    let bytes = outcome.result.unwrap();
    assert_eq!(bytes.len(), total);
    assert_eq!(&bytes[size..], b"{}");
    assert!(bytes[..size].iter().all(|&b| b == b' '));
    assert_eq!(outcome.requests[1], outcome.requests[2]);
    assert!(outcome.requests[2].contains("if-range: \"one\""));
    assert_eq!(outcome.charged, 3);
    assert_eq!(outcome.capacity, ACTIVE_BYTES);
}

#[tokio::test]
async fn a_different_revision_cannot_repair_an_interrupted_range() {
    // Arrange
    let replies = interrupted_tail("changed");

    // Act
    let outcome = probe(Provider::PyPi, replies).await;

    // Assert
    assert_eq!(outcome.result, Err(Failure::Invalid));
    assert_eq!(outcome.charged, 3);
    assert_eq!(outcome.capacity, ACTIVE_BYTES);
}

#[tokio::test]
async fn ordinary_reads_cannot_turn_a_tag_denial_into_absence() {
    // Arrange
    let url = "https://registry.npmjs.org/-/package/@example%2fkit/dist-tags";
    let ctx = Transport::fixture(Provider::Npm, vec![(401, HeaderMap::new(), vec![])]);

    // Act
    let response = ctx.get(url).await;

    // Assert
    assert!(matches!(response, Err(Failure::Invalid)));
    assert_eq!(ctx.requests(), [url]);
}

/// A dropped HTTP dispatcher must never try to access the underlying socket.
struct Unpolled;

impl hyper::rt::Read for Unpolled {
    fn poll_read(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<std::io::Result<()>> {
        unreachable!("dispatcher was dropped")
    }
}

impl hyper::rt::Write for Unpolled {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        unreachable!("dispatcher was dropped")
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        unreachable!("dispatcher was dropped")
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        unreachable!("dispatcher was dropped")
    }
}

#[tokio::test]
async fn closing_the_connection_before_dispatch_is_retryable_without_an_io_cause() {
    // Arrange
    // A real TCP close races the request write and may report EOF or reset instead.
    // Drop the dispatcher first to always exercise hyper's unadorned canceled error.
    let (mut client, connection) = hyper::client::conn::http1::handshake(Unpolled)
        .await
        .unwrap();

    drop(connection);
    let request = hyper::Request::new(reqwest::Body::from(""));
    let error = client.send_request(request).await.unwrap_err();

    // Act
    let retryable = retryable_causes(Some(&error), false);

    // Assert
    assert!(error.is_canceled());
    assert!(retryable);
}

#[test]
fn nested_invalid_framing_overrides_an_outer_interruption() {
    // Arrange
    let malformed = std::io::Error::from(std::io::ErrorKind::InvalidData);

    // Act
    let retryable = retryable_causes(Some(&malformed), true);

    // Assert
    assert!(!retryable);
}
