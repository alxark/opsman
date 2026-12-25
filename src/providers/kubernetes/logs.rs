use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};
use jiff::Timestamp;
use k8s_openapi::api::core::v1::{Pod, PodSpec};
use kube::{
    Api, Client, Config,
    api::{LogParams, ObjectMeta},
};
use tokio::{sync::mpsc, time::timeout};

use super::{Cluster, api_error, valid_component, valid_label};
use crate::core::{ConnectionRequests, LogChoice, LogEvent, LogSource, ResourceAction, Result};
use crate::{debug, i18n};

struct PodLogs {
    config: Arc<Config>,
    requests: ConnectionRequests,
    namespace: String,
    pod: String,
    container: String,
}

pub(super) fn actions(cluster: &Cluster, meta: &ObjectMeta, spec: &PodSpec) -> Vec<ResourceAction> {
    let (Some(namespace), Some(pod)) = (&meta.namespace, &meta.name) else {
        return Vec::new();
    };
    if !valid_label(namespace) || pod.len() > 253 || !pod.split('.').all(valid_component) {
        return Vec::new();
    }
    let choices: Vec<_> = spec
        .containers
        .iter()
        .chain(spec.init_containers.iter().flatten())
        .map(|c| &c.name)
        .chain(spec.ephemeral_containers.iter().flatten().map(|c| &c.name))
        .filter(|name| valid_label(name))
        .map(|container| LogChoice {
            name: container.clone(),
            source: Arc::new(PodLogs {
                config: cluster.log_config.clone(),
                requests: cluster.requests.clone(),
                namespace: namespace.clone(),
                pod: pod.clone(),
                container: container.clone(),
            }),
        })
        .collect();
    if choices.is_empty() {
        return Vec::new();
    }
    vec![ResourceAction::Logs {
        title: format!("{namespace}/{pod}"),
        all_label: i18n::ALL_CONTAINERS,
        choices,
    }]
}

#[async_trait]
impl LogSource for PodLogs {
    async fn stream(&self, lines: mpsc::Sender<LogEvent>) -> Result<()> {
        let client = Client::try_from((*self.config).clone()).map_err(super::client_error)?;
        let api = Api::<Pod>::namespaced(client, &self.namespace);
        let mut params = LogParams {
            container: Some(self.container.clone()),
            follow: true,
            timestamps: true,
            ..Default::default()
        };
        let target = format!("{}/{}/{}", self.namespace, self.pod, self.container);
        let mut cursor = Cursor::default();
        let mut delay = 0;
        loop {
            if delay > 0 {
                let wait = Duration::from_secs(delay);
                debug::log(format_args!("logs {target} reconnect in {delay}s"));
                let at = Instant::now() + wait;
                if lines
                    .send(LogEvent::ReconnectAt {
                        source: self.container.clone(),
                        at,
                    })
                    .await
                    .is_err()
                {
                    return Ok(());
                }
                tokio::time::sleep_until(at.into()).await;
                if lines.send(LogEvent::ReconnectAttempt).await.is_err() {
                    return Ok(());
                }
            }
            params.since_time = cursor.last;
            params.tail_lines = cursor.last.is_none().then_some(100);
            debug::log(format_args!(
                "logs {target} opening follow=true since={:?} tail={:?}",
                params.since_time, params.tail_lines
            ));
            let open = self
                .requests
                .track("GET pods/log", api.log_stream(&self.pod, &params));
            let result = timeout(Duration::from_secs(30), open).await;
            if delay > 0
                && lines
                    .send(LogEvent::ReconnectDone(self.container.clone()))
                    .await
                    .is_err()
            {
                return Ok(());
            }
            match result {
                Ok(Ok(reader)) => {
                    if lines.send(LogEvent::Following).await.is_err() {
                        return Ok(());
                    }
                    let mut stats = ReadStats::default();
                    let started = Instant::now();
                    debug::log(format_args!("logs {target} connected"));
                    let result = forward(reader, lines.clone(), &mut stats, &mut cursor).await;
                    stats.log(&target, started, &result);
                    match result {
                        Ok(()) => return Ok(()),
                        Err(error) if retry_read(&error) => {
                            if stats.lines > 0 || started.elapsed() >= Duration::from_secs(30) {
                                delay = 0;
                            }
                        }
                        Err(_) => return Err(i18n::LOG_FAILED),
                    }
                }
                Ok(Err(kube::Error::Api(status))) if status.code == 403 => {
                    return Err(i18n::POD_LOG_FORBIDDEN);
                }
                Ok(Err(error)) if !retry_open(&error) => return Err(api_error(error)),
                Ok(Err(_)) => {}
                Err(_) => debug::log(format_args!("logs {target} open timeout after 30s")),
            }
            delay = next_delay(delay);
        }
    }
}

fn next_delay(seconds: u64) -> u64 {
    (seconds * 2).clamp(1, 30)
}

fn retry_open(error: &kube::Error) -> bool {
    match error {
        kube::Error::Api(status) => matches!(status.code, 408 | 429 | 500 | 502..=504),
        kube::Error::HyperError(_) | kube::Error::Service(_) => true,
        _ => false,
    }
}

fn retry_read(error: &io::Error) -> bool {
    use io::ErrorKind::*;
    match error.kind() {
        Other => error.get_ref().is_some_and(|inner| {
            inner.downcast_ref::<kube::Error>().is_some_and(retry_open)
                || inner.downcast_ref::<io::Error>().is_some_and(retry_read)
        }),
        UnexpectedEof | BrokenPipe | ConnectionReset | ConnectionAborted | NotConnected
        | NetworkDown | NetworkUnreachable | HostUnreachable | TimedOut | Interrupted => true,
        _ => false,
    }
}

#[derive(Default)]
struct ReadStats {
    last_read: Option<Instant>,
    bytes: u64,
    lines: u64,
}

impl ReadStats {
    fn log(&self, target: &str, started: Instant, result: &io::Result<()>) {
        if *debug::ENABLED {
            let elapsed = started.elapsed().as_millis();
            let idle = self.last_read.unwrap_or(started).elapsed().as_millis();
            let outcome = match result {
                Ok(()) => "ended".to_owned(),
                Err(error) => format!("read failed cause={}", debug::Cause(error)),
            };
            debug::log(format_args!(
                "logs {target} {outcome} elapsed_ms={elapsed} idle_ms={idle} bytes={} lines={}",
                self.bytes, self.lines
            ));
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Cursor {
    last: Option<Timestamp>,
    count: usize,
}

impl Cursor {
    // kube rounds sinceTime down to whole seconds. Replay may include several
    // records with the same nanosecond timestamp, even with identical text.
    fn replayed(&mut self, time: Timestamp) -> bool {
        if let Some(last) = self.last {
            if time < last {
                return true;
            }
            if time == last && self.count > 0 {
                self.count -= 1;
                return true;
            }
            self.last = None;
        }
        false
    }
}

async fn forward(
    mut reader: impl AsyncBufRead + Unpin,
    lines: mpsc::Sender<LogEvent>,
    stats: &mut ReadStats,
    cursor: &mut Cursor,
) -> io::Result<()> {
    // Bound the read even when the producer never sends a newline.
    const LIMIT: u64 = 16 * 1024;
    let mut bytes = Vec::new();
    let mut size = 0;
    let mut clipped = None;
    let mut replay = *cursor;
    loop {
        bytes.clear();
        let n = (&mut reader)
            .take(LIMIT)
            .read_until(b'\n', &mut bytes)
            .await?;
        if *debug::ENABLED && n != 0 {
            stats.last_read = Some(Instant::now());
            stats.bytes += n as u64;
        }
        size += n;
        if size == 0 {
            return Ok(());
        }
        if n as u64 == LIMIT && !bytes.ends_with(b"\n") {
            clipped.get_or_insert_with(|| format!("{}…", String::from_utf8_lossy(&bytes)));
            continue;
        }
        let mut line = clipped.take().unwrap_or_else(|| {
            let text = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
            String::from_utf8_lossy(text.strip_suffix(b"\r").unwrap_or(text)).into_owned()
        });
        if let Some((stamp, _)) = line.split_once(' ')
            && let Ok(time) = stamp.parse::<Timestamp>()
        {
            if replay.replayed(time) {
                size = 0;
                continue;
            }
            if cursor.last != Some(time) {
                cursor.last = Some(time);
                cursor.count = 0;
            }
            cursor.count += 1;
            let prefix = stamp.len() + 1;
            line.drain(..prefix);
            size -= prefix;
        }
        if lines.send(LogEvent::line(line, size)).await.is_err() {
            return Ok(());
        }
        stats.lines += 1;
        size = 0;
    }
}

#[test]
fn retries_only_transient_errors_with_capped_backoff() {
    let delays = std::iter::successors(Some(0), |&delay| Some(next_delay(delay)))
        .skip(1)
        .take(7)
        .collect::<Vec<_>>();
    assert_eq!(delays, [1, 2, 4, 8, 16, 30, 30]);
    for code in [400, 401, 403, 404, 429, 502, 503, 504] {
        let status = kube::core::Status::failure("", "").with_code(code);
        assert_eq!(retry_open(&kube::Error::Api(Box::new(status))), code >= 429);
    }
    let reset = io::Error::from(io::ErrorKind::ConnectionReset);
    assert!(retry_read(&io::Error::other(reset)));
    assert!(!retry_read(&io::Error::from(
        io::ErrorKind::PermissionDenied
    )));
}

#[test]
fn interrupted_response_keeps_transport_cause_out_of_log_data() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let mock = std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        assert!(
            BufReader::new(&socket)
                .lines()
                .any(|line| line.unwrap().is_empty())
        );
        // End the response without the terminating zero-length HTTP chunk.
        write!(socket, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n7\r\nsecret\n\r\n").unwrap();
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let client = Client::try_from(Config::new(uri)).unwrap();
        let api = Api::<Pod>::namespaced(client, "test");
        let reader = api.log_stream("pod", &LogParams::default()).await.unwrap();
        let (tx, mut rx) = mpsc::channel(2);
        let mut stats = ReadStats::default();
        let error = forward(reader, tx, &mut stats, &mut Cursor::default())
            .await
            .unwrap_err();
        assert!(retry_read(&error));
        assert!(matches!(
            rx.recv().await,
            Some(LogEvent::Line { bytes: 7, .. })
        ));
        let cause = debug::Cause(&error).to_string();
        assert!(cause.contains("UnexpectedEof"), "{cause}");
        assert!(!cause.contains("secret"));
    });
    mock.join().unwrap();
}

#[test]
fn oversized_lines_do_not_swallow_the_next_record() {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let (tx, mut rx) = mpsc::channel(4);
        let mut input = vec![b'x'; 40_000];
        input.extend_from_slice(b"\n\nlast\xff");
        forward(input.as_slice(), tx, &mut ReadStats::default(), &mut Cursor::default()).await.unwrap();
        assert!(matches!(rx.recv().await, Some(LogEvent::Line {text, bytes: 40_001, ..}) if text.ends_with('…')));
        assert!(matches!(rx.recv().await, Some(LogEvent::Line {text, bytes: 1, ..}) if text.is_empty()));
        assert!(matches!(rx.recv().await, Some(LogEvent::Line {text, bytes: 5, ..}) if text == "last�"));
        assert!(rx.recv().await.is_none());
    });
}
