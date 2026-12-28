use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

use super::*;
use crate::core::{
    Cell, FilterKind, ListOptions, LogEvent, Registry, RequestTracker, ResourceAction, Traffic,
};
use crate::i18n::Language::{En, Ru};

fn traffic(tracker: &RequestTracker) -> Traffic {
    tracker.traffic()[&("kubernetes", "test".into())]
}

#[test]
fn traffic_counts_only_http_body_bytes_in_both_directions() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = Config::new(
        format!("http://{}", server.local_addr().unwrap())
            .parse()
            .unwrap(),
    );
    let payload = "запрос".as_bytes();
    let response = "ответ";
    let mock = thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        assert!(reader.by_ref().lines().any(|line| line.unwrap().is_empty()));
        let mut body = vec![0; payload.len()];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(body, payload);
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        )
        .unwrap();
    });
    let tracker = RequestTracker::default();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
        let request = http::Request::post("/example?ignored=true")
            .body(payload.to_vec())
            .unwrap();
        let text = cluster
            .requests
            .track("POST example", cluster.client.request_text(request))
            .await
            .unwrap();
        assert_eq!(text, response);
    });
    mock.join().unwrap();
    assert_eq!(
        traffic(&tracker),
        Traffic {
            completed: 1,
            received: response.len() as u64,
            sent: payload.len() as u64,
        }
    );
}

#[test]
fn overview_follows_pages_and_keeps_independent_results_on_partial_access() {
    check_overview(None);
    check_overview(Some("dev"));
}

fn check_overview(namespace: Option<&'static str>) {
    use crate::core::overview::Update;

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let config = Config::new(format!("http://{address}/proxy/hidden").parse().unwrap());
    let tracker = RequestTracker::default();
    let active = tracker.subscribe();
    let mock = thread::spawn(move || {
        for _ in 0..11 {
            let (mut socket, _) = server.accept().unwrap();
            let mut headers = BufReader::new(&socket).lines().map(|line| line.unwrap());
            let line = headers.next().unwrap();
            assert!(headers.any(|line| line.is_empty()));
            assert!(!active.borrow().is_empty());
            let path = line
                .split_whitespace()
                .nth(1)
                .unwrap()
                .split('?')
                .next()
                .unwrap();
            let path = path.strip_prefix("/proxy/hidden").unwrap_or(path);
            let scoped = !matches!(
                path,
                "/api/v1/namespaces" | "/api/v1/nodes" | "/apis/metrics.k8s.io/v1beta1/nodes"
            );
            assert_eq!(
                path.contains("/namespaces/dev/"),
                scoped && namespace.is_some()
            );
            let (status, body) = match path.replace("/namespaces/dev/", "/").as_str() {
                "/api/v1/namespaces" => ("200 OK", r#"{"items":[{"metadata":{"name":"dev"}}]}"#),
                "/api/v1/nodes" => (
                    "200 OK",
                    r#"{"items":[
                    {"metadata":{"name":"n1"},"status":{"conditions":[{"type":"Ready","status":"True"}],"allocatable":{"cpu":"1500m","memory":"1Gi"}}},
                    {"metadata":{"name":"n2"},"status":{"allocatable":{"cpu":"2","memory":"512Mi"}}}]}"#,
                ),
                "/apis/metrics.k8s.io/v1beta1/nodes" => (
                    "200 OK",
                    r#"{"items":[
                    {"metadata":{"name":"n1"},"usage":{"cpu":"500m","memory":"256Mi"}}]}"#,
                ),
                "/api/v1/pods" if line.contains("continue=next") => (
                    "200 OK",
                    r#"{"items":[
                    {"status":{"phase":"Running","conditions":[{"type":"Ready","status":"False"}]}},
                    {"status":{"phase":"Succeeded"}}]}"#,
                ),
                "/api/v1/pods" => (
                    "200 OK",
                    r#"{"metadata":{"continue":"next"},"items":[
                    {"status":{"phase":"Running","conditions":[{"type":"Ready","status":"True"}]}}]}"#,
                ),
                "/apis/apps/v1/deployments" => (
                    "200 OK",
                    r#"{"items":[{"spec":{"replicas":3},"status":{"readyReplicas":2}}]}"#,
                ),
                "/apis/apps/v1/replicasets" => (
                    "403 Forbidden",
                    r#"{"status":"Failure","code":403,"message":"private","reason":"Forbidden"}"#,
                ),
                "/apis/apps/v1/statefulsets"
                | "/apis/batch/v1/jobs"
                | "/apis/batch/v1/cronjobs" => ("200 OK", r#"{"items":[]}"#),
                "/api/v1/events" => (
                    "200 OK",
                    r#"{"items":[
                    {"involvedObject":{"kind":"Service","name":"web"},"lastTimestamp":"2026-01-01T10:00:00Z"},
                    {"type":"Warning","involvedObject":{"apiVersion":"v1","kind":"Pod","namespace":"dev","name":"worker"},
                     "series":{"count":7,"lastObservedTime":"2026-01-01T10:01:00Z"}}]}"#,
                ),
                other => panic!("unexpected request {other}"),
            };
            write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
        let (send, mut receive) = tokio::sync::mpsc::channel(16);
        cluster.overview(crate::core::overview::Overview::Cluster, namespace, send).await;
        let mut updates = 0;
        while let Some(update) = receive.recv().await {
            updates += 1;
            match update {
                Update::Cluster { endpoint, .. } => assert_eq!(endpoint, address),
                Update::Claims(..) | Update::Volumes(..) | Update::Classes(..) => panic!("unexpected storage update"),
                Update::Namespaces(n) => assert_eq!(n, Ok(1)),
                Update::Nodes(nodes) => {
                    let nodes = nodes.unwrap();
                    assert_eq!((nodes.ready, nodes.total), (1, 2));
                    assert_eq!(nodes.allocatable.cpu, Some(3.5));
                    assert_eq!(nodes.allocatable.memory, Some(1_610_612_736.));
                }
                Update::Usage(usage) => assert!(matches!(usage, Err(i18n::METRICS_PARTIAL))),
                Update::Workload(kind, counts) => match kind.id {
                    "pods" => assert_eq!(counts.unwrap(), [(i18n::HEALTHY, 1), (i18n::NOT_READY_COUNT, 1), (i18n::SUCCEEDED, 1)]),
                    "deployments" => assert_eq!(counts.unwrap(), [(i18n::PARTIAL, 1)]),
                    "replicasets" => assert_eq!(counts, Err(i18n::FORBIDDEN)),
                    _ => assert!(counts.unwrap().is_empty()),
                },
                Update::Events(events) => {
                    let events = events.unwrap();
                    assert_eq!(events[0].count, 7);
                    assert!(matches!(&events[0].action, Some(ResourceAction::Yaml { title, .. }) if title == "Pod/dev/worker"));
                    assert!(events[1].action.is_none());
                }
            }
        }
        assert_eq!(updates, 11);
        assert_eq!(traffic(&tracker).completed, 11);
        assert_eq!(traffic(&tracker).sent, 0);
        assert!(tracker.subscribe().borrow().is_empty());
    });
    mock.join().unwrap();
}

#[test]
fn yaml_loads_the_selected_object_on_demand_and_preserves_unknown_fields() {
    use k8s_openapi::serde_json::{Value, json};

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = Config::new(
        format!("http://{}", server.local_addr().unwrap())
            .parse()
            .unwrap(),
    );
    let tracker = RequestTracker::default();
    let active = tracker.subscribe();
    let mock = thread::spawn(move || {
        let list = r#"{"items":[{"metadata":{"name":"api","namespace":"test"}}]}"#;
        let object = json!({
            "apiVersion":"v1", "kind":"Pod",
            "metadata":{"namespace":"test","name":"api","resourceVersion":"123","newField":true},
            "spec":{"futureSetting":"true","containers":[{"name":"web","image":"web:2"}]},
            "status":{"phase":"Running","message":"первая\nвторая"}
        });
        for (operation, expected, status, body) in [
            ("LIST pods", "/api/v1/pods", "200 OK", list.to_owned()),
            ("GET pods", "/api/v1/namespaces/test/pods/api", "200 OK", object.to_string()),
            ("GET pods", "/api/v1/namespaces/test/pods/api", "403 Forbidden", r#"{"status":"Failure","code":403,"message":"private response","reason":"Forbidden"}"#.into()),
            ("LIST nodes", "/api/v1/nodes", "200 OK", r#"{"items":[{"metadata":{"name":"node.example"}}]}"#.into()),
            ("GET nodes", "/api/v1/nodes/node.example", "404 Not Found", r#"{"status":"Failure","code":404,"message":"gone","reason":"NotFound"}"#.into()),
        ] {
            let (mut socket, _) = server.accept().unwrap();
            let mut headers = BufReader::new(&socket).lines().map(|line| line.unwrap());
            let line = headers.next().unwrap();
            let mut parts = line.split_whitespace();
            assert_eq!(parts.next(), Some("GET"));
            assert_eq!(parts.next().unwrap().split('?').next(), Some(expected));
            assert!(headers.any(|line| line.is_empty()));
            assert_eq!(active.borrow()[0].operation, operation);
            write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        object
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
        let pods = cluster.folders()[0].kinds[0];
        let table = cluster.list(pods, &ListOptions::default()).await.unwrap();
        let [ResourceAction::Yaml { title, source }] = &table.rows[0].actions[..] else {
            panic!("missing YAML")
        };
        assert_eq!(title, "Pod/test/api");
        let text = source.load().await.unwrap();
        assert!(text.contains("apiVersion: v1"));
        let document: Value = serde_saphyr::from_str(&text).unwrap();
        assert_eq!(source.load().await, Err(i18n::FORBIDDEN));
        let nodes = cluster
            .list(cluster.resources()[0], &ListOptions::default())
            .await
            .unwrap();
        let [ResourceAction::Yaml { source, .. }] = &nodes.rows[0].actions[..] else {
            panic!("missing node YAML")
        };
        assert_eq!(source.load().await, Err(i18n::RESOURCE_GONE));
        assert!(tracker.subscribe().borrow().is_empty());
        assert_eq!(document, mock.join().unwrap());
    });
}

#[test]
fn pod_actions_follow_the_selected_container_before_eof() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let tracker = RequestTracker::default();
    let events = tracker.subscribe();
    let (resume, next) = std::sync::mpsc::channel();
    let mock = thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
        assert!(lines.next().unwrap().starts_with("GET /api/v1/pods?"));
        assert!(
            lines
                .take_while(|line| !line.is_empty())
                .any(|line| line.eq_ignore_ascii_case("accept-encoding: gzip"))
        );
        let body = r#"{"items":[{"metadata":{"namespace":"dev","name":"app-1"},"spec":{
            "containers":[{"name":"web"},{"name":"proxy"}],
            "initContainers":[{"name":"setup"}],"ephemeralContainers":[{"name":"debug"}]
        }}]}"#;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        drop(stream);

        let (mut stream, _) = server.accept().unwrap();
        let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
        let path = lines.next().unwrap();
        assert!(path.starts_with("GET /api/v1/namespaces/dev/pods/app-1/log?"));
        assert!(
            path.contains("follow=true")
                && path.contains("timestamps=true")
                && path.contains("container=proxy")
                && path.contains("tailLines=100")
        );
        assert!(
            !lines
                .take_while(|line| !line.is_empty())
                .any(|line| line.to_ascii_lowercase().starts_with("accept-encoding:"))
        );
        assert_eq!(events.borrow()[0].operation, "GET pods/log");
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n8\r\nfirst\r\ns\r\n").unwrap();
        next.recv_timeout(Duration::from_secs(3)).unwrap();
        write!(stream, "5\r\necond\r\n0\r\n\r\n").unwrap();
        drop(stream);

        let (mut stream, _) = server.accept().unwrap();
        assert!(
            BufReader::new(&stream)
                .lines()
                .any(|line| line.unwrap().is_empty())
        );
        let denied = r#"{"kind":"Status","apiVersion":"v1","status":"Failure","reason":"Forbidden","code":403,"message":"private details"}"#;
        write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{denied}", denied.len()).unwrap();
        (body.len() + 13 + denied.len()) as u64
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(
            Config::new(uri),
            tracker.for_connection("kubernetes", "test"),
        )
        .unwrap();
        let pods = cluster.folders()[0].kinds[0];
        let table = cluster.list(pods, &ListOptions::default()).await.unwrap();
        let actions = &table.rows[0].actions;
        assert_eq!(actions.len(), 2);
        let crate::core::ResourceAction::Logs { title, choices, .. } = &actions[0] else { panic!("missing logs") };
        assert_eq!(
            choices.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["web", "proxy", "setup", "debug"]
        );
        let (title, source) =
            crate::core::combine_logs(title, vec![choices[1].clone()], En).unwrap();
        assert_eq!(title, "dev/app-1/proxy");
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let before = traffic(&tracker);
        assert_eq!(before.completed, 1);
        let first = source.clone();
        let reader = tokio::spawn(async move { first.stream(tx).await });
        assert!(matches!(rx.recv().await, Some(crate::core::LogEvent::Following)));
        assert!(matches!(rx.recv().await, Some(crate::core::LogEvent::Line { text, bytes: 7, .. }) if text == "first"));
        assert_eq!(traffic(&tracker).completed, 2);
        assert_eq!(traffic(&tracker).received, before.received + 8);
        assert!(tracker.subscribe().borrow().is_empty());
        resume.send(()).unwrap();
        assert!(matches!(rx.recv().await, Some(crate::core::LogEvent::Line { text, bytes: 6, .. }) if text == "second"));
        reader.await.unwrap().unwrap();
        assert_eq!(traffic(&tracker).received, before.received + 13);
        let (tx, _) = tokio::sync::mpsc::channel(1);
        assert_eq!(source.stream(tx).await, Err(i18n::POD_LOG_FORBIDDEN));
        assert!(tracker.subscribe().borrow().is_empty());
    });
    assert_eq!(
        traffic(&tracker),
        Traffic {
            completed: 3,
            received: mock.join().unwrap(),
            sent: 0
        }
    );
}

#[test]
fn log_reconnect_resumes_without_replaying_the_boundary_or_partial_line() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = Config::new(
        format!("http://{}", server.local_addr().unwrap())
            .parse()
            .unwrap(),
    );
    let mock = thread::spawn(move || {
        let earlier = "2026-12-24T20:09:39.1Z earlier\n";
        let same = "2026-12-24T20:09:39.987654321Z same\n";
        let next = "2026-12-24T20:09:40Z complete\n";
        let mut received = 0;
        for resumed in [false, true] {
            let (mut socket, _) = server.accept().unwrap();
            let mut headers = BufReader::new(&socket).lines().map(|line| line.unwrap());
            let path = headers.next().unwrap();
            assert!(headers.any(|line| line.is_empty()));
            assert!(path.contains("timestamps=true") && path.contains("follow=true"));
            let body = if resumed {
                assert!(
                    path.contains("sinceTime=2026-12-24T20%3A09%3A39Z"),
                    "{path}"
                );
                assert!(!path.contains("tailLines"));
                format!("{earlier}{same}{same}{same}{next}")
            } else {
                assert!(path.contains("tailLines=100") && !path.contains("sinceTime"));
                format!("{earlier}{same}{same}2026-12-24T20:09:40Z comp")
            };
            write!(socket, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{body}\r\n", body.len()).unwrap();
            received += body.len() as u64;
            if resumed {
                write!(socket, "0\r\n\r\n").unwrap();
            }
        }
        received
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let tracker = RequestTracker::default();
        let cluster = Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
        let pod: k8s_openapi::api::core::v1::Pod = serde_saphyr::from_str(
            "metadata: {namespace: dev, name: app}\nspec: {containers: [{name: web}]}",
        )
        .unwrap();
        let actions = logs::actions(&cluster, &pod.metadata, pod.spec.as_ref().unwrap());
        let crate::core::ResourceAction::Logs { choices, .. } = &actions[0] else {
            panic!("missing logs")
        };
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let before = traffic(&tracker);
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            choices[0].source.stream(tx),
        )
        .await
        .unwrap()
        .unwrap();
        let mut output = Vec::new();
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            match event {
                LogEvent::Line { text, bytes, .. } => {
                    assert_eq!(bytes, text.len() + 1);
                    output.push(text);
                }
                LogEvent::Following => events.push("live"),
                LogEvent::ReconnectAt { .. } => events.push("wait"),
                LogEvent::ReconnectAttempt => events.push("retry"),
                LogEvent::ReconnectDone(_) => events.push("done"),
                LogEvent::Notice(_) => panic!("unexpected notice"),
            }
        }
        assert_eq!(events, ["live", "wait", "retry", "done", "live"]);
        assert_eq!(output, ["earlier", "same", "same", "same", "complete"]);
        assert!(tracker.subscribe().borrow().is_empty());
        assert_eq!(traffic(&tracker).completed, before.completed + 2);
        assert_eq!(
            traffic(&tracker).received,
            before.received + mock.join().unwrap()
        );
    });
}

#[test]
fn selected_context_is_used_and_forbidden_nodes_do_not_block_namespaces() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = Kubeconfig::from_yaml(&format!(
        r#"
apiVersion: v1
kind: Config
current-context: admin
clusters:
- name: shared
  cluster: {{server: "http://{}"}}
contexts:
- name: reader
  context: {{cluster: shared, user: reader}}
- name: admin
  context: {{cluster: shared, user: admin}}
users:
- name: admin
  user: {{token: test-admin}}
- name: reader
  user: {{token: test-reader}}
"#,
        server.local_addr().unwrap()
    ))
    .unwrap();
    let provider = Kubernetes(config);
    let mut registry = Registry::default();
    registry.register(Ok(Kubernetes(provider.0.clone())));
    assert_eq!(
        registry
            .connections
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["admin", "reader"]
    );

    let tracker = RequestTracker::default();
    let events = tracker.subscribe();
    let mock = thread::spawn(move || {
        let denied = r#"{"kind":"Status","apiVersion":"v1","status":"Failure","reason":"Forbidden","code":403,"message":"private details"}"#;
        let items = r#"{"kind":"PartialObjectMetadataList","apiVersion":"meta.k8s.io/v1","items":[{"metadata":{"name":"z"}},{"metadata":{"name":"a"}}]}"#;
        let nodes = r#"{"kind":"NodeList","apiVersion":"v1","items":[
            {"metadata":{"name":"pending"}},
            {"metadata":{"name":"external"},"status":{
                "addresses":[{"type":"ExternalIP","address":"2001:db8::1"}],
                "conditions":[{"type":"Ready","status":"False"}]}},
            {"metadata":{"name":"a","creationTimestamp":"2026-03-01T00:20:30+02:00"},
             "spec":{"unschedulable":true,"podCIDR":"10.12.0.0/24"},"status":{
                "nodeInfo":{"kubeletVersion":"v1.33.1","osImage":"Linux","architecture":"arm64","containerRuntimeVersion":"containerd://2.0.0"},
                "capacity":{"cpu":"8","memory":"32Gi","pods":"110"},
                "addresses":[{"type":"Hostname","address":"host"},{"type":"ExternalIP","address":"192.0.2.1"},{"type":"InternalIP","address":"10.0.1.2"}],
                "conditions":[{"type":"MemoryPressure","status":"False"},{"type":"Ready","status":"True"}]}},
            {"metadata":{"name":"lost"},"status":{"conditions":[{"type":"Ready","status":"Unknown"}]}}
        ]}"#;
        for (path, status, body) in [
            ("/version", "403 Forbidden", denied),
            ("/apis/storage.k8s.io/v1", "403 Forbidden", denied),
            ("/api/v1/nodes", "403 Forbidden", denied),
            ("/api/v1/namespaces", "200 OK", items),
            ("/api/v1/nodes", "200 OK", nodes),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            {
                let active = events.borrow();
                assert_eq!(active.len(), 1);
                assert_eq!(active[0].provider, "kubernetes");
                assert_eq!(&*active[0].connection, "reader");
                assert_eq!(
                    active[0].operation,
                    match path {
                        "/version" => "GET version",
                        "/apis/storage.k8s.io/v1" => "GET storage.k8s.io/v1",
                        "/api/v1/nodes" => "LIST nodes",
                        _ => "LIST namespaces",
                    }
                );
            }
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            assert!(lines.next().unwrap().starts_with(&format!("GET {path}")));
            let headers = lines
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            assert!(
                headers
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("authorization: Bearer test-reader"))
            );
            if path == "/api/v1/nodes" {
                assert!(
                    !headers
                        .iter()
                        .any(|line| line.contains("PartialObjectMetadata"))
                );
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });

    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let session = provider.connect(tracker.for_connection(provider.id(), "reader")).await.unwrap();
        assert!(session.folders()[1].kinds == storage::STORAGE.kinds);
        assert!(tracker.subscribe().borrow().is_empty());
        assert_eq!(provider.0.current_context.as_deref(), Some("admin"));
        let kinds = session.resources();
        assert_eq!(kinds[0].id, "nodes");
        assert_eq!(kinds[1].id, "namespaces");
        let options = ListOptions::default();
        assert_eq!(session.list(kinds[0], &options).await.err(), Some(i18n::FORBIDDEN));
        assert!(tracker.subscribe().borrow().is_empty());
        let table = session.list(kinds[1], &options).await.unwrap();
        assert_eq!(table.columns[0].1, FilterKind::None);
        assert!(table.rows.iter().all(|row| !row.has_details()));
        assert_eq!(
            table
                .rows
                .iter()
                .map(|row| row.cells[0].display(Ru))
                .collect::<Vec<_>>(),
            ["a", "z"]
        );

        let table = session.list(kinds[0], &options).await.unwrap();
        assert!(matches!(table.rows[0].actions.as_slice(), [ResourceAction::Yaml { title, .. }] if title == "Node/a"));
        assert_eq!(table.columns.iter().map(|&(_, kind)| kind).collect::<Vec<_>>(), [
            FilterKind::Regex,
            FilterKind::Ip,
            FilterKind::Multi(&[i18n::READY, i18n::NOT_READY, i18n::UNKNOWN]),
            FilterKind::DateRange,
        ]);
        assert!(matches!(table.rows[0].cells[3], Cell::DateTime {utc, ..} if utc.date() == jiff::civil::date(2026, 2, 28)));
        assert_eq!(
            table
                .columns
                .iter()
                .map(|(label, _)| En.get(*label))
                .collect::<Vec<_>>(),
            ["Name", "IP address", "Status", "Created (UTC)"]
        );
        let rows = |lang| {
            table
                .rows
                .iter()
                .map(|row| {
                    row.cells
                        .iter()
                        .map(|c| c.display(lang))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(En),
            [
                ["a", "10.0.1.2", "Ready", "2026-02-28 22:20:30"],
                ["external", "2001:db8::1", "NotReady", "—"],
                ["lost", "—", "Unknown", "—"],
                ["pending", "—", "Unknown", "—"],
            ]
        );
        assert_eq!(
            rows(Ru)[0],
            ["a", "10.0.1.2", "Готова", "2026-02-28 22:20:30"]
        );
        let detail = |index: usize, label, lang| {
            table.rows[index]
                .details
                .iter()
                .find(|(key, _)| *key == label)
                .unwrap()
                .1
                .display(lang)
        };
        assert_eq!(detail(0, i18n::KUBELET, En), "v1.33.1");
        assert_eq!(detail(0, i18n::MEMORY_CAPACITY, Ru), "32Gi");
        assert_eq!(detail(0, i18n::POD_CIDR, En), "10.12.0.0/24");
        assert_eq!(detail(0, i18n::CORDON, En), "Yes");
        assert_eq!(detail(0, i18n::CORDON, Ru), "Да");
        assert_eq!(detail(3, i18n::KUBELET, En), "—");
    });
    mock.join().unwrap();
}

#[test]
fn switching_namespaces_starts_a_fresh_list_even_if_the_server_ignores_limit() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let tracker = RequestTracker::default();
    let events = tracker.subscribe();
    let mock = thread::spawn(move || {
        let mut previous = None;
        for ns in ["alpha", "beta"] {
            let (mut stream, _) = server.accept().unwrap();
            {
                let active = events.borrow();
                assert_eq!(active.len(), 1);
                assert_eq!(active[0].operation, "LIST pods");
                if let Some(last) = previous.replace(active[0].clone()) {
                    assert!(!Arc::ptr_eq(&last, &active[0]));
                }
            }
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            let request = lines.next().unwrap();
            assert!(request.starts_with(&format!("GET /api/v1/namespaces/{ns}/pods?")));
            assert!(request.contains("limit=1 "));
            assert!(lines.any(|line| line.is_empty()));
            let body = format!(
                r#"{{"items":[
                {{"metadata":{{"namespace":"{ns}","name":"one"}}}},
                {{"metadata":{{"namespace":"{ns}","name":"two"}}}}
            ]}}"#
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(
            Config::new(uri),
            tracker.for_connection("kubernetes", "test"),
        )
        .unwrap();
        let pods = cluster.folders()[0].kinds[0];
        for ns in ["alpha", "beta"] {
            let options = ListOptions {
                namespace: Some(ns.into()),
                limit: 1,
                ..Default::default()
            };
            let mut table = cluster.list(pods, &options).await.unwrap();
            assert!(tracker.subscribe().borrow().is_empty());
            assert!(table.has_more());
            assert_eq!(table.rows.len(), 1);
            assert_eq!(table.rows[0].cells[1].display(En), ns);
            table.reveal_buffered(options.limit);
            assert!(!table.has_more());
            assert_eq!(table.rows.len(), 2);
            assert_eq!(table.rows[1].cells[0].display(En), "two");
            assert_eq!(table.rows[1].cells[1].display(En), ns);
        }
    });
    mock.join().unwrap();
}

#[test]
fn pod_summary_follows_its_own_pages_and_respects_namespace_selection() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let mock = thread::spawn(move || {
        let first = r#"{"metadata":{"continue":"stats"},"columnDefinitions":[{"name":"Ready"},{"name":"Status"}],
            "rows":[{"cells":["1/1","Running"]},{"cells":["0/1","CrashLoopBackOff"]}]}"#;
        let last = r#"{"columnDefinitions":[{"name":"Ready"},{"name":"Status"}],
            "rows":[{"cells":["2/2","Running"]}]}"#;
        let full = r#"{"metadata":{"continue":"rows"},"items":[{"metadata":{"name":"api","namespace":"alpha"}}]}"#;
        for (path, token, body) in [
            ("/api/v1/pods", None, full),
            ("/api/v1/pods", None, first),
            ("/api/v1/pods", Some("stats"), last),
            ("/api/v1/pods", Some("rows"), r#"{"items":[]}"#),
            ("/api/v1/namespaces/alpha/pods", None, last),
            ("/api/v1/namespaces/beta/pods", None, last),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            let line = lines.next().unwrap();
            assert!(line.starts_with(&format!("GET {path}?")));
            assert_eq!(line.contains("continue="), token.is_some());
            if let Some(token) = token {
                assert!(line.contains(&format!("continue={token}")));
            }
            let summary = body.contains("columnDefinitions");
            assert!(line.contains(if summary { "limit=500" } else { "limit=100" }));
            assert_eq!(line.contains("includeObject=None"), summary);
            assert_eq!(
                lines
                    .take_while(|line| !line.is_empty())
                    .any(|line| line.contains("as=Table")),
                summary
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let tracker = RequestTracker::default();
        let cluster = Arc::new(
            Cluster::new(
                Config::new(uri),
                tracker.for_connection("kubernetes", "test"),
            )
            .unwrap(),
        );
        let kinds = cluster.folders()[0].kinds;
        let pods = kinds[0];
        assert!(cluster.clone().summary(kinds[1], None).is_none());
        let table = cluster.list(pods, &ListOptions::default()).await.unwrap();
        let counts = cluster.clone().summary(pods, None).unwrap().await.unwrap();
        assert_eq!(counts, [(i18n::HEALTHY, 2), (i18n::NOT_READY_COUNT, 1)]);
        assert_eq!(table.rows.len(), 1);
        assert!(
            !cluster
                .list(pods, table.next.as_ref().unwrap())
                .await
                .unwrap()
                .has_more()
        );
        for ns in ["alpha", "beta"] {
            let counts = cluster
                .clone()
                .summary(pods, Some(ns))
                .unwrap()
                .await
                .unwrap();
            assert_eq!(counts, [(i18n::HEALTHY, 1)]);
        }
        assert_eq!(
            cluster.summary(pods, Some("../pods")).unwrap().await,
            Err(i18n::API_ERROR)
        );
        assert_eq!(traffic(&tracker).completed, 6);
    });
    mock.join().unwrap();
}

#[test]
fn workload_pages_stay_in_the_selected_namespace_and_preserve_rows_on_error() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let mock = thread::spawn(move || {
        for (ns, limit, token, status, body) in [
            (
                "alpha",
                2,
                None,
                "200 OK",
                r#"{"metadata":{"continue":"a1"},"items":[{"metadata":{"namespace":"alpha","name":"one"}},{"metadata":{"namespace":"alpha","name":"two"}}]}"#,
            ),
            (
                "alpha",
                2,
                Some("a1"),
                "403 Forbidden",
                r#"{"status":"Failure","code":403,"message":"denied","reason":"Forbidden"}"#,
            ),
            (
                "alpha",
                2,
                Some("a1"),
                "200 OK",
                r#"{"metadata":{"continue":"a2"},"items":[{"metadata":{"namespace":"alpha","name":"three"}}]}"#,
            ),
            (
                "alpha",
                2,
                Some("a2"),
                "200 OK",
                r#"{"metadata":{"continue":"a2"},"items":[]}"#,
            ),
            (
                "alpha",
                2,
                Some("a2"),
                "410 Gone",
                r#"{"status":"Failure","code":410,"message":"expired","reason":"Expired"}"#,
            ),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            let request = lines.next().unwrap();
            assert!(request.starts_with(&format!("GET /api/v1/namespaces/{ns}/pods?")));
            assert!(request.contains(&format!("limit={limit}")));
            assert_eq!(request.contains("continue="), token.is_some());
            if let Some(token) = token {
                assert!(request.contains(&format!("continue={token}")));
            }
            assert!(lines.any(|line| line.is_empty()));
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let tracker = RequestTracker::default();
        let cluster = Cluster::new(
            Config::new(uri),
            tracker.for_connection("kubernetes", "test"),
        )
        .unwrap();
        let options = ListOptions {
            namespace: Some("alpha".into()),
            limit: 2,
            ..Default::default()
        };
        let pods = cluster.folders()[0].kinds[0];
        let mut table = cluster.list(pods, &options).await.unwrap();
        let next = table.next.as_ref().unwrap();
        assert_eq!(cluster.list(pods, next).await.err(), Some(i18n::FORBIDDEN));
        table.append(cluster.list(pods, next).await.unwrap());
        assert_eq!(
            table
                .rows
                .iter()
                .map(|row| row.cells[0].display(En))
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        let next = table.next.as_ref().unwrap();
        assert_eq!(cluster.list(pods, next).await.err(), Some(i18n::API_ERROR));
        assert_eq!(
            cluster.list(pods, next).await.err(),
            Some(i18n::PAGE_EXPIRED)
        );
        assert_eq!(traffic(&tracker).completed, 5);
    });
    mock.join().unwrap();
}

#[test]
fn storage_overview_scopes_claims_and_events_and_keeps_cluster_results_independent() {
    use crate::core::overview::{Overview, Update};
    for namespace in [None, Some("dev")] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = Config::new(
            format!("http://{}", server.local_addr().unwrap())
                .parse()
                .unwrap(),
        );
        let tracker = RequestTracker::default();
        let mock = thread::spawn(move || {
            for _ in 0..5 {
                let (mut socket, _) = server.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map(|line| line.unwrap());
                let line = lines.next().unwrap();
                assert!(lines.any(|line| line.is_empty()));
                assert!(line.starts_with("GET ") && line.contains("limit=500"));
                let path = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .split('?')
                    .next()
                    .unwrap();
                let scoped = path.ends_with("/persistentvolumeclaims") || path.ends_with("/events");
                assert_eq!(
                    path.contains("/namespaces/dev/"),
                    scoped && namespace.is_some()
                );
                let mut status = "200 OK";
                let body = match path.replace("/namespaces/dev/", "/").as_str() {
                    "/api/v1/persistentvolumeclaims" if line.contains("continue=next") => {
                        r#"{"items":[
                        {"metadata":{"namespace":"dev","creationTimestamp":"2020-01-01T00:00:00Z"},
                         "spec":{"storageClassName":"","resources":{"requests":{"storage":"1G"}}},
                         "status":{"phase":"Pending"}}]}"#
                    }
                    "/api/v1/persistentvolumeclaims" => {
                        r#"{"metadata":{"continue":"next"},"items":[
                        {"metadata":{"namespace":"dev"},"spec":{"storageClassName":"fast","resources":{"requests":{"storage":"3Gi"}}},
                         "status":{"phase":"Bound","capacity":{"storage":"2Gi"}}}]}"#
                    }
                    "/api/v1/persistentvolumes" => {
                        r#"{"items":[
                        {"metadata":{"name":"big"},"spec":{"capacity":{"storage":"1Ti"},"persistentVolumeReclaimPolicy":"Retain"},"status":{"phase":"Released"}},
                        {"metadata":{"name":"small"},"spec":{"capacity":{"storage":"100Mi"}},"status":{"phase":"Available"}},
                        {"metadata":{"name":"bound"},"spec":{"capacity":{"storage":"2Gi"}},"status":{"phase":"Bound"}},
                        {"metadata":{"name":"gone","deletionTimestamp":"2020-01-01T00:00:00Z"},"spec":{"capacity":{"storage":"1Gi"}},"status":{"phase":"Available"}}]}"#
                    }
                    "/apis/storage.k8s.io/v1/storageclasses" if namespace.is_some() => {
                        status = "403 Forbidden";
                        r#"{"status":"Failure","code":403,"message":"private","reason":"Forbidden"}"#
                    }
                    "/apis/storage.k8s.io/v1/storageclasses" => {
                        r#"{"items":[{"metadata":{"name":"fast","annotations":{
                        "storageclass.kubernetes.io/is-default-class":"true"}},"provisioner":"example.csi"}]}"#
                    }
                    "/api/v1/events" => {
                        r#"{"items":[
                        {"involvedObject":{"kind":"Pod","name":"ignored"},"reason":"Started"},
                        {"involvedObject":{"kind":"Pod","name":"db"},"reason":"FailedMount","lastTimestamp":"2026-01-01T10:01:00Z"},
                        {"involvedObject":{"apiVersion":"v1","kind":"PersistentVolumeClaim","namespace":"dev","name":"data"},"lastTimestamp":"2026-01-01T10:00:00Z"}]}"#
                    }
                    _ => panic!("unexpected storage request {line}"),
                };
                write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let cluster =
                Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
            assert!(cluster.folders()[1].overview == Some(Overview::Storage));
            let (send, mut receive) = tokio::sync::mpsc::channel(16);
            cluster.overview(Overview::Storage, namespace, send).await;
            let mut updates = 0;
            while let Some(update) = receive.recv().await {
                updates += 1;
                match update {
                    Update::Claims(storage::PVC, Ok(data)) => {
                        assert_eq!(data.counts, [(i18n::BOUND, 1), (i18n::PENDING, 1)]);
                        assert_eq!(data.pending_over_10m, 1);
                        assert_eq!(data.totals.requested, Some(3. * 1024_f64.powi(3) + 1e9));
                        assert_eq!(data.namespaces["dev"].count, 2);
                        assert_eq!(data.classes["fast"].allocated, Some(2. * 1024_f64.powi(3)));
                        assert_eq!(data.classes["\"\""].allocated, Some(0.));
                    }
                    Update::Volumes(storage::PV, Ok(data)) => {
                        assert_eq!(data.retained, 1);
                        assert_eq!(data.available, Some(100. * 1024_f64.powi(2)));
                        assert!(data.counts.contains(&(i18n::TERMINATING, 1)));
                        assert_eq!(data.largest[0], ("big".into(), 1024_f64.powi(4)));
                    }
                    Update::Classes(storage::CLASSES, result) => {
                        if namespace.is_some() {
                            assert!(matches!(result, Err(i18n::FORBIDDEN)));
                        } else {
                            let classes = result.unwrap();
                            assert!(classes["fast"].default);
                            assert_eq!(classes["fast"].provisioner, "example.csi");
                        }
                    }
                    Update::Events(Ok(events)) => {
                        assert_eq!(events.len(), 2);
                        assert_eq!(events[0].reason, "FailedMount");
                        assert!(matches!(
                            events[1].action,
                            Some(ResourceAction::Yaml { .. })
                        ));
                    }
                    _ => panic!("unexpected storage result"),
                }
            }
            assert_eq!(updates, 4);
            assert_eq!(traffic(&tracker).completed, 5);
        });
        mock.join().unwrap();
    }
}

#[test]
fn helm_discovers_and_groups_only_release_metadata_across_pages() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = Config::new(
        format!("http://{}", server.local_addr().unwrap())
            .parse()
            .unwrap(),
    );
    let mock = thread::spawn(move || {
        let empty = r#"{"metadata":{},"items":[]}"#;
        let skip = r#"{"metadata":{"continue":"next"},"items":[]}"#;
        let first = r#"{"metadata":{"continue":"next"},"items":[
            {"metadata":{"namespace":"z","labels":{"name":"api","version":"2"}}},
            {"metadata":{"namespace":"a","labels":{"name":"api","version":"9","status":"deployed"}}}
        ]}"#;
        let last = r#"{"metadata":{},"items":[
            {"metadata":{"namespace":"a","creationTimestamp":"2026-01-01T10:00:00Z",
                "labels":{"name":"api","version":"10","status":"failed"}}},
            {"metadata":{"namespace":"a","labels":{"name":"api","version":"3","status":"deployed"}}},
            {"metadata":{"namespace":"a","labels":{"name":"bad","version":"x"}}}
        ]}"#;
        let denied = r#"{"kind":"Status","apiVersion":"v1","status":"Failure","code":403,"message":"private"}"#;
        for (limit, scoped, next, status, body) in [
            (1, false, false, "403 Forbidden", denied),
            (1, false, false, "406 Not Acceptable", "{}"),
            (1, false, false, "200 OK", empty),
            (1, false, false, "200 OK", skip),
            (1, false, true, "200 OK", last),
            (500, false, false, "200 OK", first),
            (500, false, true, "200 OK", last),
            (500, true, false, "200 OK", last),
            (500, true, false, "200 OK", skip),
            (500, true, true, "403 Forbidden", denied),
        ] {
            let (mut socket, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&socket).lines().map(|l| l.unwrap());
            let line = lines.next().unwrap();
            let path = if scoped {
                "namespaces/a/secrets"
            } else {
                "secrets"
            };
            assert!(line.starts_with(&format!("GET /api/v1/{path}?")), "{line}");
            assert!(
                line.contains("labelSelector=owner%3Dhelm%2Cname%2Cversion"),
                "{line}"
            );
            assert!(
                line.contains("fieldSelector=type%3Dhelm.sh%2Frelease.v1"),
                "{line}"
            );
            assert!(line.contains(&format!("limit={limit}")));
            assert_eq!(line.contains("continue=next"), next);
            assert!(
                lines
                    .take_while(|l| !l.is_empty())
                    .any(|l| l.eq_ignore_ascii_case(
                        "accept: application/json;as=PartialObjectMetadataList;g=meta.k8s.io;v=v1"
                    ))
            );
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let tracker = RequestTracker::default();
        let cluster = Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
        for _ in 0..3 {
            assert!(cluster.optional_folders().await.is_empty());
            assert_eq!(cluster.resources().len(), 2);
        }
        let [folder] = cluster.optional_folders().await else {
            panic!("missing HELM")
        };
        assert_eq!(folder.id, "helm");
        let kind = folder.kinds[0];
        assert!(kind.namespaced);
        let mut options = ListOptions {
            limit: 1,
            ..Default::default()
        };
        let mut table = cluster.list(kind, &options).await.unwrap();
        assert_eq!(table.rows.len(), 1);
        assert!(table.has_more());
        table.reveal_buffered(1);
        assert!(!table.has_more());
        let row = &table.rows[0];
        assert_eq!(
            row.cells.iter().map(|c| c.display(En)).collect::<Vec<_>>(),
            ["api", "a", "10", "failed"]
        );
        assert_eq!(row.details[0].1.display(En), "2026-01-01 10:00:00");
        assert!(row.actions.is_empty());
        assert_eq!(table.rows[1].cells[1].display(En), "z");
        assert_eq!(table.rows[1].cells[3].display(En), "—");
        options.namespace = Some("a".into());
        assert!(!cluster.list(kind, &options).await.unwrap().has_more());
        assert_eq!(
            cluster.list(kind, &options).await.err(),
            Some(i18n::FORBIDDEN)
        );
    });
    mock.join().unwrap();
}

#[test]
fn storage_discovery_scope_pagination_summaries_and_yaml() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let mock = thread::spawn(move || {
        let discovery = r#"{"groupVersion":"storage.k8s.io/v1","resources":[
            {"name":"volumeattributesclasses","kind":"VolumeAttributesClass","namespaced":false,"singularName":"volumeattributesclass","verbs":["list"]}]}"#;
        let pvc = r#"{"metadata":{"continue":"page2"},"items":[{
            "metadata":{"name":"data","namespace":"dev"},
            "spec":{"resources":{"requests":{"storage":"20Gi"}},"accessModes":["ReadWriteOncePod"],
                "storageClassName":"fast","volumeName":"disk","volumeAttributesClassName":"gold"},
            "status":{"phase":"Bound","capacity":{"storage":"10Gi"},"currentVolumeAttributesClassName":"silver",
                "allocatedResourceStatuses":{"storage":"ControllerResizeInProgress"}}}]}"#;
        let pv = r#"{"items":[{"metadata":{"name":"disk"},
            "spec":{"capacity":{"storage":"10Gi"},"persistentVolumeReclaimPolicy":"Retain",
                "claimRef":{"namespace":"dev","name":"data"},"csi":{"driver":"test.csi","volumeHandle":"disk-123"}},
            "status":{"phase":"Released"}}]}"#;
        let classes = r#"{"items":[{"metadata":{"name":"fast","annotations":{
            "storageclass.beta.kubernetes.io/is-default-class":"true"}},"provisioner":"test.csi",
            "allowVolumeExpansion":true,"parameters":{"type":"ssd"}},
            {"metadata":{"name":"slow"},"provisioner":"test.csi"}]}"#;
        let attributes = r#"{"items":[{"metadata":{"name":"gold"},"driverName":"test.csi","parameters":{"iops":"3000"}}]}"#;
        let claims = "/api/v1/namespaces/dev/persistentvolumeclaims";
        let volumes = "/api/v1/persistentvolumes";
        let sc = "/apis/storage.k8s.io/v1/storageclasses";
        let vac = "/apis/storage.k8s.io/v1/volumeattributesclasses";
        let attachments = "/apis/storage.k8s.io/v1/volumeattachments";
        let drivers = "/apis/storage.k8s.io/v1/csidrivers";
        let va = r#"{"items":[{"metadata":{"name":"a"},"spec":{"attacher":"test.csi","nodeName":"node-1","source":{"persistentVolumeName":"disk"}},
            "status":{"attached":true,"attachmentMetadata":{"device":"/dev/test"},"detachError":{"time":"2026-01-02T03:04:05Z","message":"busy","errorCode":9}}},
            {"metadata":{"name":"b"},"spec":{},"status":{"attached":true}},
            {"metadata":{"name":"c"},"spec":{}}]}"#;
        let csi = r#"{"items":[{"metadata":{"name":"test.csi"},"spec":{"podInfoOnMount":true,"requiresRepublish":true,
            "tokenRequests":[{"audience":"test","expirationSeconds":600}]}}]}"#;
        for (path, query, body) in [
            ("/apis/storage.k8s.io/v1", "", discovery),
            (claims, "limit=100", pvc),
            (
                claims,
                "limit=500",
                r#"{"metadata":{"continue":"summary2"},"columnDefinitions":[{"name":"Name"},{"name":"Status"}],"rows":[{"cells":["data","Bound"]}]}"#,
            ),
            (
                claims,
                "continue=summary2",
                r#"{"columnDefinitions":[{"name":"Status"}],"rows":[{"cells":["Pending"]},{"cells":["Lost"]}]}"#,
            ),
            (
                claims,
                "continue=page2",
                r#"{"items":[{"metadata":{"name":"new","namespace":"dev"},"spec":{"storageClassName":""},"status":{"phase":"Pending"}}]}"#,
            ),
            (
                "/api/v1/namespaces/dev/persistentvolumeclaims/data",
                "",
                r#"{"spec":{"futureField":"preserved"}}"#,
            ),
            (volumes, "limit=100", pv),
            (volumes, "limit=500", pv),
            (
                "/api/v1/persistentvolumes/disk",
                "",
                r#"{"metadata":{"name":"disk"}}"#,
            ),
            (sc, "limit=100", classes),
            (sc, "limit=500", classes),
            (vac, "limit=100", attributes),
            (vac, "limit=500", attributes),
            (attachments, "limit=100", va),
            (attachments, "limit=500", va),
            (drivers, "limit=100", csi),
            (drivers, "limit=500", csi),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            let line = lines.next().unwrap();
            let uri: http::Uri = line.split_whitespace().nth(1).unwrap().parse().unwrap();
            assert!(line.starts_with("GET "));
            assert_eq!(uri.path(), path);
            assert!(line.contains(query), "{line}");
            if path == claims || path == volumes {
                assert_eq!(
                    line.contains("includeObject=None"),
                    line.contains("limit=500")
                );
            }
            assert!(lines.any(|line| line.is_empty()));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let tracker = RequestTracker::default();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let mut cluster = Cluster::new(
            Config::new(uri),
            tracker.for_connection("kubernetes", "test"),
        )
        .unwrap();
        cluster.volume_attributes_classes = storage::has_attributes_classes(&cluster).await;
        let cluster = Arc::new(cluster);
        let storage = &cluster.folders()[1];
        assert!(storage.kinds == storage::WITH_ATTRIBUTES.kinds);
        let options = ListOptions {
            namespace: Some("dev".into()),
            ..Default::default()
        };
        for &kind in storage.kinds {
            let table = cluster.list(kind, &options).await.unwrap();
            let row = &table.rows[0];
            assert_eq!(row.cells.len(), table.columns.len());
            let Some(ResourceAction::Yaml { title, source }) = row.actions.last() else {
                panic!("missing YAML")
            };
            let counts = cluster
                .clone()
                .summary(kind, Some("dev"))
                .unwrap()
                .await
                .unwrap();
            let cells = row.cells.iter().map(|c| c.display(En)).collect::<Vec<_>>();
            let detail = |label| {
                row.details
                    .iter()
                    .find(|(k, _)| *k == label)
                    .unwrap()
                    .1
                    .display(En)
            };
            match kind {
                storage::PVC => {
                    assert_eq!(
                        cells,
                        [
                            "data", "dev", "Bound", "20Gi", "10Gi", "fast", "RWOP", "disk", "—"
                        ]
                    );
                    assert_eq!(detail(i18n::RESIZE_STATUS), "ControllerResizeInProgress");
                    assert_eq!(detail(i18n::CURRENT_ATTRIBUTES), "silver");
                    assert_eq!(
                        counts,
                        [(i18n::BOUND, 1), (i18n::PENDING, 1), (i18n::LOST, 1)]
                    );
                    let next = cluster
                        .list(kind, table.next.as_ref().unwrap())
                        .await
                        .unwrap();
                    assert_eq!(next.rows[0].cells[5].display(En), "\"\"");
                    assert_eq!(title, "PersistentVolumeClaim/dev/data");
                    assert!(source.load().await.unwrap().contains("preserved"));
                }
                storage::PV => {
                    assert_eq!(counts, [(i18n::RELEASED, 1)]);
                    assert_eq!(cells[6], "dev/data");
                    assert_eq!(detail(i18n::VOLUME_HANDLE), "disk-123");
                    assert_eq!(title, "PersistentVolume/disk");
                    assert!(source.load().await.unwrap().contains("disk"));
                }
                storage::CLASSES => {
                    assert_eq!(
                        cells,
                        ["fast", "test.csi", "Yes", "Delete", "Immediate", "Yes", "—"]
                    );
                    assert_eq!(counts, [(i18n::DEFAULT_CLASS, 1), (i18n::OTHER_CLASSES, 1)]);
                    assert_eq!(detail(i18n::PARAMETERS), "type=ssd");
                }
                storage::ATTRIBUTES => {
                    assert_eq!(cells, ["gold", "test.csi", "iops=3000", "—"]);
                    assert_eq!(counts, [(i18n::TOTAL, 1)]);
                    assert_eq!(title, "VolumeAttributesClass/gold");
                }
                storage::ATTACHMENTS => {
                    assert_eq!(
                        cells,
                        [
                            "a", "disk", "node-1", "test.csi", "Yes", "—", "[9] busy", "—"
                        ]
                    );
                    assert_eq!(detail(i18n::DETACH_TIME), "2026-01-02 03:04:05");
                    assert_eq!(detail(i18n::ATTACH_METADATA), "device=/dev/test");
                    assert_eq!(
                        counts,
                        [(i18n::FAILED, 1), (i18n::ATTACHED, 1), (i18n::PENDING, 1)]
                    );
                    assert_eq!(title, "VolumeAttachment/a");
                }
                storage::DRIVERS => {
                    assert_eq!(cells, ["test.csi", "Yes", "Yes", "No", "Persistent", "—"]);
                    assert_eq!(detail(i18n::TOKEN_REQUESTS), "test (600s)");
                    assert_eq!(detail(i18n::REPUBLISH), "Yes");
                    assert_eq!(counts, [(i18n::TOTAL, 1)]);
                    assert_eq!(title, "CSIDriver/test.csi");
                }
                _ => panic!("unexpected storage resource"),
            }
        }
    });
    mock.join().unwrap();
    assert_eq!(traffic(&tracker).completed, 17);
}

#[test]
fn storage_links_fetch_the_exact_object_and_scope_events_and_consumers() {
    use crate::core::{Inspection, Report};
    use storage::{ATTACHMENTS, DRIVERS, PV, PVC};
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let mock = thread::spawn(move || {
        let events = "/api/v1/namespaces/dev/events";
        let pods = "/api/v1/namespaces/dev/pods";
        let attachments = "/apis/storage.k8s.io/v1/volumeattachments";
        let denied = r#"{"status":"Failure","message":"denied","reason":"Forbidden","code":403}"#;
        for (path, query, status, body) in [
            (
                "/api/v1/namespaces/dev/persistentvolumeclaims/data",
                "",
                "200 OK",
                r#"{"metadata":{"namespace":"dev","name":"data","uid":"uid-1"},"spec":{"volumeName":"disk","storageClassName":"fast"}}"#,
            ),
            (
                events,
                "limit=500",
                "200 OK",
                r#"{"metadata":{"continue":"next"},"items":[
                {"involvedObject":{"uid":"old"},"reason":"stale"},
                {"involvedObject":{"uid":"uid-1"},"reason":"scheduled","lastTimestamp":"2026-01-01T10:00:00Z"}]}"#,
            ),
            (
                events,
                "continue=next",
                "200 OK",
                r#"{"items":[{"involvedObject":{"uid":"uid-1"},
                "type":"Warning","reason":"failed","message":"no capacity","count":3,"lastTimestamp":"2026-01-02T10:00:00Z"}]}"#,
            ),
            (
                pods,
                "limit=500",
                "200 OK",
                r#"{"metadata":{"continue":"more"},"items":[
                {"metadata":{"namespace":"dev","name":"other"},"spec":{"volumes":[{"persistentVolumeClaim":{"claimName":"data-2"}}]}}]}"#,
            ),
            (
                pods,
                "continue=more",
                "200 OK",
                r#"{"items":[{"metadata":{"namespace":"dev","name":"db"},
                "spec":{"volumes":[{"persistentVolumeClaim":{"claimName":"data"}},{"persistentVolumeClaim":{"claimName":"data"}}]}}]}"#,
            ),
            (
                "/api/v1/namespaces/dev/pods/db",
                "",
                "200 OK",
                r#"{"metadata":{"namespace":"dev","name":"db"},
                "spec":{"volumes":[{"persistentVolumeClaim":{"claimName":"data"}}]}}"#,
            ),
            (
                attachments,
                "limit=500",
                "200 OK",
                r#"{"items":[
                {"metadata":{"name":"a"},"spec":{"source":{"persistentVolumeName":"disk"}}},
                {"metadata":{"name":"b"},"spec":{"source":{"persistentVolumeName":"other"}}}]}"#,
            ),
            (
                "/apis/storage.k8s.io/v1/csinodes",
                "limit=500",
                "200 OK",
                r#"{"items":[
                {"metadata":{"name":"node-1"},"spec":{"drivers":[{"name":"test.csi"}]}},
                {"metadata":{"name":"node-2"},"spec":{"drivers":[{"name":"other.csi"}]}}]}"#,
            ),
            (
                "/api/v1/nodes/node-1",
                "",
                "200 OK",
                r#"{"metadata":{"name":"node-1"}}"#,
            ),
            (
                "/api/v1/events",
                "involvedObject.uid",
                "403 Forbidden",
                denied,
            ),
            (
                "/api/v1/persistentvolumes/gone",
                "",
                "404 Not Found",
                r#"{"status":"Failure","message":"gone","reason":"NotFound","code":404}"#,
            ),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            let line = lines.next().unwrap();
            let uri: http::Uri = line.split_whitespace().nth(1).unwrap().parse().unwrap();
            assert!(line.starts_with("GET "));
            assert_eq!(uri.path(), path);
            assert!(line.contains(query), "{line}");
            if path == events {
                assert!(
                    line.contains("fieldSelector=involvedObject.uid%3Duid-1"),
                    "{line}"
                );
            }
            assert!(lines.any(|line| line.is_empty()));
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let tracker = RequestTracker::default();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(
            Config::new(uri),
            tracker.for_connection("kubernetes", "test"),
        )
        .unwrap();
        let object = |path: &str| ListOptions {
            object: Some(path.into()),
            ..Default::default()
        };
        for (kind, path) in [
            (PVC, "data"),
            (PV, "dev/data"),
            (PVC, "dev/../bad"),
            (PV, "bad?query"),
        ] {
            assert_eq!(
                cluster.list(kind, &object(path)).await.err(),
                Some(i18n::API_ERROR)
            );
        }
        let table = cluster.list(PVC, &object("dev/data")).await.unwrap();
        let row = &table.rows[0];
        assert!(matches!(&row.cells[7], Cell::Link(PV, path) if path == "disk"));
        let [
            ResourceAction::Inspect(events),
            ResourceAction::Inspect(pods),
            ResourceAction::Yaml { .. },
        ] = row.actions.as_slice()
        else {
            panic!("missing actions")
        };
        let Report::Events(events) = cluster.inspect(events).await.unwrap() else {
            panic!()
        };
        assert_eq!(events.len(), 2);
        assert_eq!((&*events[0].reason, events[0].count), ("failed", 3));
        let Report::Links(workloads::PODS, paths) = cluster.inspect(pods).await.unwrap() else {
            panic!()
        };
        assert_eq!(paths, ["dev/db"]);
        let pod = cluster
            .list(workloads::PODS, &object(&paths[0]))
            .await
            .unwrap();
        assert!(
            pod.rows[0]
                .details
                .iter()
                .any(|(_, cell)| matches!(cell, Cell::Link(PVC, path) if path == "dev/data"))
        );
        for (source, name, target, expected) in [
            (PV, "disk", ATTACHMENTS, "a"),
            (DRIVERS, "test.csi", resources::NODES, "node-1"),
        ] {
            let query = Inspection::Related {
                source,
                namespace: None,
                name: name.into(),
                target,
            };
            let Report::Links(kind, paths) = cluster.inspect(&query).await.unwrap() else {
                panic!()
            };
            assert!(kind == target);
            assert_eq!(paths, [expected]);
        }
        let nodes = cluster
            .list(resources::NODES, &object("node-1"))
            .await
            .unwrap();
        assert_eq!(nodes.rows[0].cells[0].display(En), "node-1");
        let query = Inspection::Events {
            namespace: None,
            uid: "uid-2".into(),
        };
        assert_eq!(cluster.inspect(&query).await.err(), Some(i18n::FORBIDDEN));
        assert_eq!(
            cluster.list(PV, &object("gone")).await.err(),
            Some(i18n::RESOURCE_GONE)
        );
        assert_eq!(traffic(&tracker).completed, 11);
    });
    mock.join().unwrap();
}

#[test]
fn workloads_list_all_namespaces_with_filterable_columns_and_details() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}", server.local_addr().unwrap())
        .parse()
        .unwrap();
    let mock = thread::spawn(move || {
        let pods = r#"{"metadata":{"continue":"next"},"items":[
            {"metadata":{"namespace":"z","name":"worker"}},
            {
            "metadata":{"namespace":"a","name":"worker","creationTimestamp":"2026-03-01T10:00:00Z"},
            "spec":{"nodeName":"node-1","containers":[{"name":"app","image":"app:v2"}]},
            "status":{"phase":"Running","podIP":"10.0.1.3",
                "containerStatuses":[{"name":"app","ready":true,"restartCount":2,"image":"app:v2","imageID":"id"}]}
        }]}"#;
        let controller = r#"{"items":[{
            "metadata":{"namespace":"a","name":"worker"},
            "spec":{"replicas":3,"selector":{},"template":{"spec":{"containers":[{"name":"app","image":"app:v2"}]}}},
            "status":{"replicas":3,"readyReplicas":2,"availableReplicas":1}
        }]}"#;
        let jobs = r#"{"items":[{
            "metadata":{"namespace":"a","name":"worker"},
            "status":{"conditions":[{"type":"Complete","status":"True"}],"succeeded":1,"completionTime":"2026-03-01T11:00:00Z"}
        }]}"#;
        let cron_jobs = r#"{"items":[{
            "metadata":{"namespace":"a","name":"worker"},
            "spec":{"schedule":"0 * * * *","timeZone":"UTC","suspend":true,"jobTemplate":{}},
            "status":{"active":[{"name":"worker-1"}],"lastScheduleTime":"2026-03-01T10:00:00Z"}
        }]}"#;
        for (path, body) in [
            ("/api/v1/pods", pods),
            ("/apis/apps/v1/deployments", controller),
            ("/apis/apps/v1/replicasets", controller),
            ("/apis/apps/v1/statefulsets", controller),
            ("/apis/batch/v1/jobs", jobs),
            ("/apis/batch/v1/cronjobs", cron_jobs),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(|line| line.unwrap());
            let request = lines.next().unwrap();
            assert!(request.starts_with(&format!("GET {path}?")), "{request}");
            assert!(request.contains("limit=100"));
            assert!(!request.contains("continue="));
            assert!(lines.any(|line| line.is_empty()));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });

    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let cluster = Cluster::new(
            Config::new(uri),
            RequestTracker::default().for_connection("kubernetes", "test"),
        )
        .unwrap();
        let [folder, storage] = cluster.folders() else {
            panic!("expected Workloads and Storage")
        };
        assert_eq!(En.get(storage.label), "Storage");
        assert_eq!(En.get(folder.label), "Workloads");
        assert_eq!(
            folder
                .kinds
                .iter()
                .map(|k| En.get(k.label))
                .collect::<Vec<_>>(),
            [
                "Pods",
                "Deployments",
                "ReplicaSets",
                "StatefulSets",
                "Jobs",
                "CronJobs"
            ]
        );
        for &kind in folder.kinds {
            assert!(kind.namespaced);
            let table = cluster.list(kind, &ListOptions::default()).await.unwrap();
            assert_eq!(table.has_more(), kind.id == "pods");
            for row in &table.rows {
                assert_eq!(row.cells.len(), table.columns.len());
                assert!(!row.details.is_empty());
                assert!(matches!(
                    row.actions.last(),
                    Some(ResourceAction::Yaml { .. })
                ));
                for ((_, filter), cell) in table.columns.iter().zip(&row.cells) {
                    match (filter, cell) {
                        (FilterKind::Regex | FilterKind::Ip, Cell::Value(_))
                        | (FilterKind::Regex, Cell::Link(..)) => {}
                        (FilterKind::Multi(choices), Cell::Label(label)) => {
                            assert!(choices.contains(label))
                        }
                        (FilterKind::DateRange, Cell::DateTime { .. }) => {}
                        (FilterKind::DateRange, Cell::Value(missing)) => assert_eq!(missing, "—"),
                        _ => panic!("{}: incompatible filter {filter:?}", kind.id),
                    }
                }
            }
            let row = &table.rows[0];
            let cells = row
                .cells
                .iter()
                .map(|cell| cell.display(En))
                .collect::<Vec<_>>();
            assert_eq!(&cells[..2], ["worker", "a"]);
            let detail = |label| {
                row.details
                    .iter()
                    .find(|(key, _)| *key == label)
                    .unwrap()
                    .1
                    .display(En)
            };
            match kind.id {
                "pods" => {
                    assert_eq!(row.state, Some(i18n::RUNNING));
                    assert_eq!(table.rows.len(), 2);
                    assert_eq!(table.rows[1].cells[1].display(En), "z");
                    assert_eq!(table.rows[1].cells[2].display(En), "Unknown");
                    assert_eq!(
                        &cells[2..],
                        ["Running", "2", "10.0.1.3", "node-1", "2026-03-01 10:00:00"]
                    );
                    assert_eq!(table.columns[4].1, FilterKind::Ip);
                    assert_eq!(detail(i18n::IMAGES), "app:v2");
                }
                "deployments" | "replicasets" | "statefulsets" => {
                    assert_eq!(row.state, Some(i18n::PARTIAL));
                    assert_eq!(&cells[2..4], ["2/3", "1"]);
                    assert_eq!(detail(i18n::IMAGES), "app:v2");
                }
                "jobs" => {
                    assert_eq!(row.state, Some(i18n::SUCCEEDED));
                    assert_eq!(&cells[2..5], ["0", "1", "0"]);
                    assert_eq!(detail(i18n::COMPLETED), "2026-03-01 11:00:00");
                }
                "cronjobs" => {
                    assert_eq!(row.state, Some(i18n::SUSPENDED));
                    assert_eq!(
                        &cells[2..6],
                        ["0 * * * *", "Yes", "1", "2026-03-01 10:00:00"]
                    );
                    assert_eq!(detail(i18n::TIME_ZONE), "UTC");
                }
                _ => panic!("unexpected resource kind"),
            }
        }
    });
    mock.join().unwrap();
}
