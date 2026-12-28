use http::{HeaderValue, header::ACCEPT};
use k8s_openapi::{
    api::core::v1::{PersistentVolume, PersistentVolumeClaim, Pod},
    serde_json::Value,
};
use kube::{
    Resource,
    api::ListParams,
    core::{ListMeta, Request},
};
use serde::Deserialize;

use super::super::workloads::PODS;
use super::{Cluster, ResourceKind, advance, api_error, storage};
use crate::{
    core::Result,
    i18n::{self, Text},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    metadata: ListMeta,
    column_definitions: Option<Vec<Column>>,
    rows: Option<Vec<Row>>,
    items: Option<Vec<Item>>,
}

#[derive(Deserialize)]
struct Column {
    name: String,
}

#[derive(Deserialize)]
struct Row {
    cells: Vec<Value>,
    #[serde(default)]
    conditions: Vec<Condition>,
}

#[derive(Deserialize)]
struct Condition {
    #[serde(rename = "type")]
    kind: String,
    status: String,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    metadata: Metadata,
    #[serde(default)]
    status: Status,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Metadata {
    #[serde(rename = "deletionTimestamp")]
    deleted: Option<serde::de::IgnoredAny>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Status {
    phase: String,
    conditions: Vec<Condition>,
}

fn pod_state(status: &Status) -> Text {
    let condition = |kind: &str| status.conditions.iter().find(|c| c.kind == kind);
    match status.phase.as_str() {
        "Running"
            if condition("ContainersReady")
                .or_else(|| condition("Ready"))
                .is_some_and(|c| c.status == "True") =>
        {
            i18n::HEALTHY
        }
        "Running" => i18n::NOT_READY_COUNT,
        "Succeeded" => i18n::SUCCEEDED,
        "Failed" => i18n::FAILED,
        "Pending" => i18n::PENDING,
        _ => i18n::UNKNOWN,
    }
}

fn table_state(row: &Row, ready: usize, status: usize) -> Result<Text> {
    // The Status cell is a display reason, not the phase (e.g. Error during a restart).
    if let Some(done) = row
        .conditions
        .iter()
        .find(|c| c.kind == "Completed" && c.status == "True")
    {
        return Ok(match done.reason.as_str() {
            "Succeeded" => i18n::SUCCEEDED,
            "Failed" => i18n::FAILED,
            _ => i18n::UNKNOWN,
        });
    }
    let cell = |i: usize| {
        row.cells
            .get(i)
            .and_then(Value::as_str)
            .ok_or(i18n::API_ERROR)
    };
    Ok(match cell(status)? {
        "Running" => {
            let (n, total) = cell(ready)?.split_once('/').ok_or(i18n::API_ERROR)?;
            let n = n.parse::<u32>().map_err(|_| i18n::API_ERROR)?;
            let total = total.parse::<u32>().map_err(|_| i18n::API_ERROR)?;
            if n == total && total > 0 {
                i18n::HEALTHY
            } else {
                i18n::NOT_READY_COUNT
            }
        }
        "Completed" | "Succeeded" => i18n::SUCCEEDED,
        "Failed" | "Evicted" => i18n::FAILED,
        "Pending" | "ContainerCreating" | "PodInitializing" | "SchedulingGated" => i18n::PENDING,
        s if s.starts_with("Init:") => i18n::PENDING,
        "Unknown" | "" => i18n::UNKNOWN,
        _ => i18n::NOT_READY_COUNT,
    })
}

pub(super) async fn load(
    cluster: &Cluster,
    kind: ResourceKind,
    namespace: Option<&str>,
    mut add: impl FnMut(Text),
) -> Result<()> {
    let request = Request::new(match kind {
        PODS => Pod::url_path(&(), namespace),
        storage::PVC => PersistentVolumeClaim::url_path(&(), namespace),
        storage::PV => PersistentVolume::url_path(&(), None),
        _ => return Err(i18n::UNKNOWN_KIND),
    });
    let operation = format!("LIST {}", kind.id);
    let mut params = ListParams::default().limit(500);
    let mut table = true;
    loop {
        let mut list = request.list(&params).map_err(|_| i18n::API_ERROR)?;
        if table {
            list.headers_mut().insert(
                ACCEPT,
                HeaderValue::from_static(
                    "application/json;as=Table;g=meta.k8s.io;v=v1,application/json;q=0.9",
                ),
            );
            *list.uri_mut() = format!("{}&includeObject=None", list.uri())
                .parse()
                .map_err(|_| i18n::API_ERROR)?;
        }
        let page: Page = match cluster
            .requests
            .track(&operation, cluster.client.request(list))
            .await
        {
            Err(kube::Error::Api(error)) if table && error.code == 406 => {
                table = false;
                continue;
            }
            other => other.map_err(api_error)?,
        };
        if let Some(items) = page.items {
            table = false;
            for item in items {
                add(if kind == PODS {
                    pod_state(&item.status)
                } else if item.metadata.deleted.is_some() {
                    i18n::TERMINATING
                } else {
                    storage::phase(&item.status.phase)
                });
            }
        } else if table {
            let columns = page.column_definitions.unwrap_or_default();
            let index = |name| {
                columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(name))
            };
            let Some(status) = index("Status") else {
                table = false;
                continue;
            };
            let rows = page.rows.unwrap_or_default();
            if kind == PODS {
                let Some(ready) = index("Ready") else {
                    table = false;
                    continue;
                };
                for row in rows {
                    add(table_state(&row, ready, status)?);
                }
            } else {
                for row in rows {
                    let phase = row
                        .cells
                        .get(status)
                        .and_then(Value::as_str)
                        .ok_or(i18n::API_ERROR)?;
                    add(storage::phase(phase));
                }
            }
        } else {
            return Err(i18n::API_ERROR);
        }
        if !advance(&mut params, page.metadata.continue_)? {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    use flate2::{Compression, write::GzEncoder};
    use kube::Config;

    use super::*;
    use crate::core::RequestTracker;

    fn serve(
        compress: bool,
        responses: &[(&str, &str)],
        check: impl Fn(usize, &str, &str) + Send,
    ) -> Result<Vec<Text>> {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = Config::new(
            format!("http://{}", server.local_addr().unwrap())
                .parse()
                .unwrap(),
        );
        config.disable_compression = !compress;
        let tracker = RequestTracker::default();
        thread::scope(|scope| {
            let mock = scope.spawn(move || {
                let mut bytes = 0;
                for (i, (status, body)) in responses.iter().enumerate() {
                    let (mut socket, _) = server.accept().unwrap();
                    let mut lines = BufReader::new(&socket).lines().map(|line| line.unwrap());
                    let line = lines.next().unwrap();
                    assert!(line.starts_with("GET /api/v1/pods?") && line.contains("limit=500"));
                    let headers = lines
                        .take_while(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                        .to_lowercase();
                    assert_eq!(headers.contains("accept-encoding: gzip"), compress);
                    check(i, &line, &headers);
                    let (encoding, data) = if compress {
                        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
                        gzip.write_all(body.as_bytes()).unwrap();
                        ("Content-Encoding: gzip\r\n", gzip.finish().unwrap())
                    } else {
                        ("", body.as_bytes().to_vec())
                    };
                    write!(
                        socket,
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                         {encoding}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    )
                    .unwrap();
                    socket.write_all(&data).unwrap();
                    bytes += data.len() as u64;
                }
                bytes
            });
            let result = tokio::runtime::Runtime::new().unwrap().block_on(async {
                let cluster =
                    Cluster::new(config, tracker.for_connection("kubernetes", "test")).unwrap();
                let mut states = Vec::new();
                load(&cluster, PODS, None, |state| states.push(state)).await?;
                Ok(states)
            });
            let traffic = tracker.traffic()[&("kubernetes", "test".into())];
            assert_eq!(traffic.completed, responses.len() as u64);
            assert_eq!(traffic.received, mock.join().unwrap());
            assert_eq!(traffic.sent, 0);
            result
        })
    }

    #[test]
    fn compressed_tables_follow_continuations_and_count_encoded_bytes() {
        let first = r#"{"kind":"Table","metadata":{"continue":"next"},
            "columnDefinitions":[{"name":"Name"},{"name":"Ready"},{"name":"Status"}],
            "rows":[
                {"cells":["web","2/2","Running"]},
                {"cells":["api","1/2","Running"]},
                {"cells":["worker","0/1","CrashLoopBackOff"]},
                {"cells":["done","0/1","Completed"],"conditions":[{"type":"Completed","status":"True","reason":"Succeeded"}]}
            ]}"#;
        let next = r#"{"kind":"Table","columnDefinitions":[{"name":"Status"},{"name":"Ready"}],
            "rows":[
                {"cells":["OOMKilled","0/1"],"conditions":[{"type":"Completed","status":"True","reason":"Failed"}]},
                {"cells":["Init:0/1","0/1"]},{"cells":["Running","0/0"]},{"cells":["Unknown","0/1"]}
            ]}"#;
        let actual = serve(
            true,
            &[("200 OK", first), ("200 OK", next)],
            |i, line, headers| {
                assert!(headers.contains("application/json;as=table;g=meta.k8s.io;v=v1"));
                assert!(line.contains("&includeObject=None"));
                assert_eq!(line.contains("continue=next"), i == 1);
            },
        )
        .unwrap();
        assert_eq!(
            actual,
            [
                i18n::HEALTHY,
                i18n::NOT_READY_COUNT,
                i18n::NOT_READY_COUNT,
                i18n::SUCCEEDED,
                i18n::FAILED,
                i18n::PENDING,
                i18n::NOT_READY_COUNT,
                i18n::UNKNOWN,
            ]
        );
    }

    #[test]
    fn table_refused_retries_json_and_respects_disabled_compression() {
        let refusal =
            r#"{"status":"Failure","code":406,"reason":"NotAcceptable","message":"no table"}"#;
        let list = r#"{"items":[{"status":{"phase":"Running","conditions":[
            {"type":"Ready","status":"False"},{"type":"ContainersReady","status":"True"}]}}]}"#;
        let actual = serve(
            false,
            &[("406 Not Acceptable", refusal), ("200 OK", list)],
            |i, line, headers| {
                assert_eq!(headers.contains("as=table"), i == 0);
                assert_eq!(line.contains("includeObject"), i == 0);
            },
        )
        .unwrap();
        assert_eq!(actual, [i18n::HEALTHY]);
    }

    #[test]
    fn forbidden_second_page_discards_counts_without_retrying_json() {
        let page = r#"{"metadata":{"continue":"next"},
            "columnDefinitions":[{"name":"Ready"},{"name":"Status"}],
            "rows":[{"cells":["1/1","Running"]}]}"#;
        let denied = r#"{"status":"Failure","code":403,"reason":"Forbidden","message":"denied"}"#;
        let result = serve(
            true,
            &[("200 OK", page), ("403 Forbidden", denied)],
            |i, line, headers| {
                assert!(headers.contains("as=table"));
                assert_eq!(line.contains("continue=next"), i == 1);
            },
        );
        assert_eq!(result, Err(i18n::FORBIDDEN));
    }
}
