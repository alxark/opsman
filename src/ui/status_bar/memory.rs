use std::time::Duration;

use gpui::{Context, Task, Window, div, prelude::*};

use crate::{i18n, ui::Settings};

pub(super) struct Memory {
    mib: Option<u64>,
    _timer: Task<()>,
}

impl Memory {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let timer = cx.spawn(async |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let mib = process_memory_mib();
                let result = this.update(cx, |this, cx| {
                    if this.mib != mib {
                        this.mib = mib;
                        cx.notify();
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        });
        Self {
            mib: process_memory_mib(),
            _timer: timer,
        }
    }
}

impl Render for Memory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = cx.global::<Settings>().language;
        let value = match self.mib {
            Some(mib) => format!("{mib} {}", lang.get(i18n::MIB)),
            None => "—".to_owned(),
        };
        div()
            .id("process-memory")
            .aria_label(format!("{}: {value}", lang.get(i18n::MEMORY)))
            .child(value)
    }
}

#[cfg(target_os = "macos")]
fn process_memory_mib() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: RUSAGE_INFO_V0 selects this buffer layout; only read it on success.
    unsafe {
        let result = libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V0,
            usage.as_mut_ptr().cast(),
        );
        (result == 0).then(|| usage.assume_init().ri_phys_footprint.div_ceil(1024 * 1024))
    }
}

#[cfg(not(target_os = "macos"))]
fn process_memory_mib() -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
#[test]
fn reads_current_process_footprint() {
    assert!(process_memory_mib().is_some_and(|mib| mib > 0));
}
