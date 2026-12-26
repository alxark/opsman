use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use tokio::sync::watch;

use crate::debug;

pub struct ApiRequest {
    pub provider: &'static str,
    pub connection: Arc<str>,
    pub operation: String,
    pub started: Instant,
}

pub type ActiveRequests = watch::Receiver<Vec<Arc<ApiRequest>>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    pub completed: u64,
    pub received: u64,
    pub sent: u64,
}

#[derive(Default)]
struct Counters {
    completed: AtomicU64,
    received: AtomicU64,
    sent: AtomicU64,
}

type Account = (&'static str, Arc<str>);
pub type AccountTraffic = BTreeMap<Account, Traffic>;

#[derive(Clone, Default)]
pub struct RequestTracker {
    active: watch::Sender<Vec<Arc<ApiRequest>>>,
    accounts: Arc<Mutex<BTreeMap<Account, Arc<Counters>>>>,
}

impl RequestTracker {
    pub fn subscribe(&self) -> ActiveRequests {
        self.active.subscribe()
    }

    pub fn traffic(&self) -> AccountTraffic {
        self.accounts
            .lock()
            .unwrap()
            .iter()
            .map(|(key, counters)| {
                (
                    key.clone(),
                    Traffic {
                        completed: counters.completed.load(Ordering::Relaxed),
                        received: counters.received.load(Ordering::Relaxed),
                        sent: counters.sent.load(Ordering::Relaxed),
                    },
                )
            })
            .collect()
    }

    pub fn for_connection(&self, provider: &'static str, name: &str) -> ConnectionRequests {
        let name: Arc<str> = name.into();
        let counters = self
            .accounts
            .lock()
            .unwrap()
            .entry((provider, name.clone()))
            .or_default()
            .clone();
        ConnectionRequests {
            provider,
            name,
            active: self.active.clone(),
            counters,
        }
    }
}

#[derive(Clone)]
pub struct ConnectionRequests {
    counters: Arc<Counters>,
    provider: &'static str,
    pub name: Arc<str>,
    active: watch::Sender<Vec<Arc<ApiRequest>>>,
}

impl ConnectionRequests {
    pub fn received(&self, bytes: u64) {
        self.counters.received.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn sent(&self, bytes: u64) {
        self.counters.sent.fetch_add(bytes, Ordering::Relaxed);
    }

    // Only pass operation names, never URLs, parameters or credentials.
    pub async fn track<T, E: std::error::Error + 'static>(
        &self,
        operation: impl Into<String>,
        call: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let request = Arc::new(ApiRequest {
            provider: self.provider,
            connection: self.name.clone(),
            operation: operation.into(),
            started: Instant::now(),
        });
        self.active
            .send_modify(|active| active.push(request.clone()));
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        debug::log(format_args!(
            "api #{id} send {} {}",
            self.provider, request.operation
        ));
        let mut guard = InFlight {
            context: self,
            request,
            id,
            completed: false,
        };
        let result = call.await;
        guard.completed = true;
        self.counters.completed.fetch_add(1, Ordering::Relaxed);
        if *debug::ENABLED {
            let elapsed = guard.request.started.elapsed().as_millis();
            match &result {
                Ok(_) => debug::log(format_args!("api #{id} ok elapsed_ms={elapsed}")),
                Err(error) => debug::log(format_args!(
                    "api #{id} failed elapsed_ms={elapsed} cause={}",
                    debug::Cause(error)
                )),
            }
        }
        result
    }
}

struct InFlight<'a> {
    context: &'a ConnectionRequests,
    request: Arc<ApiRequest>,
    id: u64,
    completed: bool,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.context.active.send_modify(|active| {
            active.retain(|request| !Arc::ptr_eq(request, &self.request));
        });
        if !self.completed {
            debug::log(format_args!(
                "api #{} cancelled elapsed_ms={}",
                self.id,
                self.request.started.elapsed().as_millis()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        task::{Context, Waker},
    };

    use super::*;

    #[test]
    fn overlapping_calls_notify_and_cancel_independently() {
        let tracker = RequestTracker::default();
        let mut events = tracker.subscribe();
        let a = tracker.for_connection("one", "prod");
        let b = tracker.for_connection("two", "prod");
        let mut cx = Context::from_waker(Waker::noop());
        let mut first = Box::pin(a.track("LIST", pending::<std::io::Result<()>>()));
        let mut second = Box::pin(a.track("LIST", pending::<std::io::Result<()>>()));
        let mut third = Box::pin(b.track("LIST", pending::<std::io::Result<()>>()));
        assert!(!events.has_changed().unwrap());
        for call in [&mut first, &mut second, &mut third] {
            assert!(call.as_mut().poll(&mut cx).is_pending());
            assert!(events.has_changed().unwrap());
            events.mark_unchanged();
        }
        assert_eq!(events.borrow().len(), 3);
        let oldest = events.borrow()[0].clone();
        drop(second);
        assert!(events.has_changed().unwrap());
        assert!(Arc::ptr_eq(&events.borrow()[0], &oldest));
        drop(first);
        assert_eq!(events.borrow().len(), 1);
        assert_eq!(events.borrow()[0].provider, "two");
        drop(third);
        assert!(events.borrow().is_empty());
        assert!(tracker.traffic().values().all(|t| t.completed == 0));
    }

    #[test]
    fn traffic_survives_reconnects_but_not_across_providers() {
        let tracker = RequestTracker::default();
        let a = tracker.for_connection("one", "prod");
        let b = tracker.for_connection("two", "prod");
        a.received(42);
        b.sent(8);
        tracker.for_connection("one", "prod").received(1);
        let stats = tracker.traffic();
        assert_eq!(stats.len(), 2);
        assert_eq!(
            stats[&("one", "prod".into())],
            Traffic {
                completed: 0,
                received: 43,
                sent: 0
            }
        );
        assert_eq!(
            stats[&("two", "prod".into())],
            Traffic {
                completed: 0,
                received: 0,
                sent: 8
            }
        );
    }
}
