use std::{sync::Arc, time::Instant};

use async_trait::async_trait;
use futures_util::future::{join, join_all};
use tokio::sync::mpsc;

use super::Result;
use crate::i18n::{self, Language};

#[derive(Debug)]
pub enum LogEvent {
    // A finite source just sends lines and completes, without entering follow mode.
    Following,
    ReconnectAt {
        source: String,
        at: Instant,
    },
    ReconnectAttempt,
    ReconnectDone(String),
    Line {
        text: String,
        bytes: usize,
        received: Instant,
    },
    Notice(String),
}

impl LogEvent {
    pub fn line(text: String, bytes: usize) -> Self {
        Self::Line {
            text,
            bytes,
            received: Instant::now(),
        }
    }

    fn with_prefix(mut self, name: &str) -> Self {
        match &mut self {
            Self::Following
            | Self::ReconnectAt { .. }
            | Self::ReconnectAttempt
            | Self::ReconnectDone(_) => {}
            Self::Line { text, .. } | Self::Notice(text) => *text = format!("[{name}] {text}"),
        }
        self
    }
}

#[async_trait]
pub trait LogSource: Send + Sync {
    async fn stream(&self, lines: mpsc::Sender<LogEvent>) -> Result<()>;
}

#[derive(Clone)]
pub struct LogChoice {
    pub name: String,
    pub source: Arc<dyn LogSource>,
}

pub fn combine_logs(
    title: &str,
    mut choices: Vec<LogChoice>,
    lang: Language,
) -> Option<(String, Arc<dyn LogSource>)> {
    match choices.as_slice() {
        [] => return None,
        [only] => return Some((format!("{title}/{}", only.name), only.source.clone())),
        _ => {}
    }
    choices.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let names = choices
        .iter()
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>()
        .join(",");
    Some((
        format!("{title}/{names}"),
        Arc::new(Combined { choices, lang }),
    ))
}

struct Combined {
    choices: Vec<LogChoice>,
    lang: Language,
}

#[async_trait]
impl LogSource for Combined {
    async fn stream(&self, lines: mpsc::Sender<LogEvent>) -> Result<()> {
        // Keep all reads inside the tab's worker so aborting it drops even idle streams.
        let lines = &lines;
        let results = join_all(self.choices.iter().map(|choice| async move {
            let (tx, mut rx) = mpsc::channel::<LogEvent>(8);
            let forward = async move {
                while let Some(line) = rx.recv().await {
                    if lines.send(line.with_prefix(&choice.name)).await.is_err() {
                        break;
                    }
                }
            };
            let (result, ()) = join(choice.source.stream(tx), forward).await;
            if let Err(error) = result {
                let _ = lines
                    .send(LogEvent::Notice(format!(
                        "[{}] {}",
                        choice.name,
                        self.lang.get(error)
                    )))
                    .await;
            }
            result
        }))
        .await;
        if results.iter().all(Result::is_err) {
            Err(i18n::LOG_FAILED)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::i18n;
    use tokio::sync::Notify;

    struct Generator(Option<Arc<Notify>>);

    #[async_trait]
    impl LogSource for Generator {
        async fn stream(&self, lines: mpsc::Sender<LogEvent>) -> Result<()> {
            let Some(resume) = &self.0 else {
                return Err(i18n::POD_LOG_FORBIDDEN);
            };
            lines.send(LogEvent::line("ready".into(), 5)).await.unwrap();
            resume.notified().await;
            lines.send(LogEvent::line("done".into(), 4)).await.unwrap();
            Ok(())
        }
    }

    #[test]
    fn selections_are_canonical_and_a_failed_source_does_not_stop_others() {
        let resume = Arc::new(Notify::new());
        let mut choices = ["web", "setup", "api"].map(|name| LogChoice {
            name: name.into(),
            source: Arc::new(Generator((name != "setup").then(|| resume.clone()))),
        });
        let combine = |items| combine_logs("pod", items, Language::En);
        assert!(combine(Vec::new()).is_none());
        let (title, source) = combine(choices.to_vec()).unwrap();
        choices.reverse();
        assert_eq!(title, combine(choices.to_vec()).unwrap().0);
        assert_eq!(title, "pod/api,setup,web");
        assert_eq!(
            combine(vec![choices[0].clone(), choices[2].clone()])
                .unwrap()
                .0,
            "pod/api,web"
        );

        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (tx, mut rx) = mpsc::channel(1);
            let worker = tokio::spawn(async move { source.stream(tx).await });
            let mut first = Vec::new();
            for _ in 0..3 {
                let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                    .await
                    .unwrap()
                    .unwrap();
                first.push(match event {
                    LogEvent::Line { text, bytes: 5, .. } | LogEvent::Notice(text) => text,
                    other => panic!("unexpected event: {other:?}"),
                });
            }
            first.sort();
            assert_eq!(
                first,
                [
                    "[api] ready".to_string(),
                    format!("[setup] {}", Language::En.get(i18n::POD_LOG_FORBIDDEN)),
                    "[web] ready".to_string(),
                ]
            );
            resume.notify_waiters();
            let mut last =
                [rx.recv().await.unwrap(), rx.recv().await.unwrap()].map(|event| match event {
                    LogEvent::Line { text, bytes: 4, .. } => text,
                    other => panic!("unexpected event: {other:?}"),
                });
            last.sort();
            assert_eq!(last, ["[api] done", "[web] done"]);
            worker.await.unwrap().unwrap();
        });
    }
}
