use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

use super::*;
use crate::core::{Cell, FilterKind, Registry};
use crate::i18n::Language::{En, Ru};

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
            ("/api/v1/nodes", "403 Forbidden", denied),
            ("/api/v1/namespaces", "200 OK", items),
            ("/api/v1/nodes", "200 OK", nodes),
        ] {
            let (mut stream, _) = server.accept().unwrap();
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
        let session = provider.connect("reader").await.unwrap();
        assert_eq!(provider.0.current_context.as_deref(), Some("admin"));
        let kinds = session.resources();
        assert_eq!(kinds[0].id, "nodes");
        assert_eq!(kinds[1].id, "namespaces");
        assert_eq!(session.list(kinds[0]).await.err(), Some(i18n::FORBIDDEN));
        let table = session.list(kinds[1]).await.unwrap();
        assert_eq!(table.columns[0].1, FilterKind::None);
        assert!(table.rows.iter().all(|row| row.details.is_empty()));
        assert_eq!(
            table
                .rows
                .iter()
                .map(|row| row.cells[0].display(Ru))
                .collect::<Vec<_>>(),
            ["a", "z"]
        );

        let table = session.list(kinds[0]).await.unwrap();
        assert_eq!(table.columns.iter().map(|&(_, kind)| kind).collect::<Vec<_>>(), [
            FilterKind::Regex,
            FilterKind::Ip,
            FilterKind::Multi(&[i18n::READY, i18n::NOT_READY, i18n::UNKNOWN]),
            FilterKind::DateRange,
        ]);
        assert!(matches!(table.rows[0].cells[3], Cell::DateTime {utc, ..} if utc == jiff::civil::date(2026, 2, 28)));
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
