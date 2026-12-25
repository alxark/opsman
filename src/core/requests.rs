use std::{
    sync::{
        Arc,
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

#[derive(Default)]
pub struct RequestTracker(watch::Sender<Vec<Arc<ApiRequest>>>);

impl RequestTracker {
    pub fn subscribe(&self) -> ActiveRequests {
        self.0.subscribe()
    }

    pub fn for_connection(&self, provider: &'static str, name: &str) -> ConnectionRequests {
        ConnectionRequests {
            provider,
            name: name.into(),
            active: self.0.clone(),
        }
    }
}

#[derive(Clone)]
pub struct ConnectionRequests {
    provider: &'static str,
    pub name: Arc<str>,
    active: watch::Sender<Vec<Arc<ApiRequest>>>,
}

impl ConnectionRequests {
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
    }
}
