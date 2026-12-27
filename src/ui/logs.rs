use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Context, Entity, FollowMode, ListAlignment, ListState, Pixels, ScrollHandle, SharedString,
    Task, Window, div, list, point, prelude::*, px, rgb, svg,
};
use tokio::{runtime::Handle, sync::mpsc, task::JoinHandle};

use super::{
    Palette, Settings,
    filters::{Changed, Input, Query, button, checkbox},
};
use crate::core::{FilterKind, LogEvent, LogSource, Result};
use crate::i18n::{self, Language, Text};

const MAX_LINES: usize = 5_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const BATCH: usize = 256;
const LOG_FONT: &str = "Menlo";
const LOG_SIZE: f32 = 0.75;

struct Worker(JoinHandle<Result<()>>);

impl Worker {
    fn start(runtime: &Handle, source: Arc<dyn LogSource>) -> (Self, mpsc::Receiver<LogEvent>) {
        let (sender, receiver) = mpsc::channel(BATCH);
        let task = runtime.spawn(async move { source.stream(sender).await });
        (Self(task), receiver)
    }
}

#[derive(Default)]
struct Stats {
    bytes: u64,
    lines: u64,
    last: Option<Instant>,
    following: bool,
    reconnects: u64,
    reconnecting: HashMap<String, Instant>,
    finished: Option<Result<()>>,
}

impl Stats {
    fn receive(&mut self, event: LogEvent) -> Option<String> {
        match event {
            LogEvent::Following => {
                self.following = true;
                None
            }
            LogEvent::ReconnectAt { source, at } => {
                self.reconnecting.insert(source, at);
                None
            }
            LogEvent::ReconnectAttempt => {
                self.reconnects += 1;
                None
            }
            LogEvent::ReconnectDone(source) => {
                self.reconnecting.remove(&source);
                None
            }
            LogEvent::Line {
                text,
                bytes,
                received,
            } => {
                self.bytes += bytes as u64;
                self.lines += 1;
                self.last = self.last.max(Some(received));
                Some(text)
            }
            LogEvent::Notice(message) => Some(message),
        }
    }

    fn status(&self) -> Text {
        match self.finished {
            Some(Err(_)) => i18n::LOG_ERROR,
            Some(Ok(())) if self.following => i18n::LOG_ENDED,
            Some(Ok(())) => i18n::LOG_LOADED,
            None if !self.reconnecting.is_empty() => i18n::LOG_RECONNECTING,
            None if self.following => i18n::LOG_LIVE,
            None => i18n::LOADING,
        }
    }

    fn size(&self, lang: Language) -> String {
        lang.bytes(self.bytes)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Dropping a Tokio JoinHandle alone detaches even an idle stream.
        self.0.abort();
    }
}

#[derive(Default)]
struct Buffer {
    lines: VecDeque<SharedString>,
    bytes: usize,
    query: Query,
    // Absolute line numbers avoid renumbering matches on each eviction.
    first: usize,
    visible: VecDeque<(usize, Option<Pixels>)>,
}

impl Buffer {
    fn content_width(&mut self, window: &Window) -> Pixels {
        let mut style = window.text_style();
        style.font_family = LOG_FONT.into();
        let size = gpui::rems(LOG_SIZE).to_pixels(window.rem_size());
        let fonts = window.text_system();
        let advance = fonts.layout_width(fonts.resolve_font(&style.font()), size, '0');
        let mut widest = px(0.);
        for (index, width) in &mut self.visible {
            let width = width.get_or_insert_with(|| {
                let text = &self.lines[*index - self.first];
                if text.is_ascii() && !text.contains('\t') {
                    advance * text.len() as f32
                } else {
                    fonts
                        .shape_line(text.clone(), size, &[style.to_run(text.len())], None)
                        .width
                }
            });
            widest = widest.max(*width);
        }
        widest.ceil()
    }

    fn filter(&mut self, text: &str) {
        self.query = Query::parse(FilterKind::Regex, text);
        self.visible.clear();
        self.visible
            .extend(self.lines.iter().enumerate().filter_map(|(i, line)| {
                self.query
                    .matches_text(line)
                    .then_some((self.first + i, None))
            }));
    }

    fn visible_line(&self, index: usize) -> &SharedString {
        &self.lines[self.visible[index].0 - self.first]
    }

    fn append(&mut self, batch: impl Iterator<Item = String>) -> usize {
        let mut removed = 0;
        for line in batch {
            if self.query.matches_text(&line) {
                self.visible
                    .push_back((self.first + self.lines.len(), None));
            }
            self.bytes += line.len();
            self.lines.push_back(line.into());
            while self.lines.len() > MAX_LINES || self.bytes > MAX_BYTES {
                self.bytes -= self.lines.pop_front().unwrap().len();
                if self.visible.front().is_some_and(|&(i, _)| i == self.first) {
                    self.visible.pop_front();
                    removed += 1;
                }
                self.first += 1;
            }
        }
        removed
    }
}

pub(super) struct LogView {
    pub wrap_lines: bool,
    buffer: Buffer,
    filter: Entity<Input>,
    list: ListState,
    horizontal: ScrollHandle,
    grab: Pixels,
    stats: Stats,
    tick: Option<Task<()>>,
    _reader: Task<()>,
}

impl LogView {
    pub fn new(
        runtime: &Handle,
        source: Arc<dyn LogSource>,
        wrap_lines: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Input::new(i18n::LOG_FILTER, i18n::REGEX_HINT, cx));
        cx.subscribe(&filter, |view, input, _: &Changed, cx| {
            view.buffer.filter(&input.read(cx).text);
            view.horizontal.set_offset(point(px(0.), px(0.)));
            view.list.reset(view.buffer.visible.len());
            view.list.set_follow_mode(FollowMode::Tail);
            cx.notify();
        })
        .detach();
        let (mut worker, mut receiver) = Worker::start(runtime, source);
        let reader = cx.spawn(async move |this, cx| {
            let mut batch = Vec::with_capacity(BATCH);
            while receiver.recv_many(&mut batch, BATCH).await != 0 {
                let result = this.update(cx, |view, cx| {
                    let lines = batch
                        .drain(..)
                        .filter_map(|event| view.stats.receive(event));
                    let end = view.buffer.visible.len();
                    let removed = view.buffer.append(lines);
                    let added = view.buffer.visible.len() + removed - end;
                    if added > 0 {
                        view.list.splice(end..end, added);
                    }
                    if removed > 0 {
                        view.list.splice(0..removed, 0);
                    }
                    cx.notify();
                });
                if result.is_err() {
                    return;
                }
                // Coalesce bursts without monopolizing the UI thread.
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
            }
            let result = (&mut worker.0).await.unwrap_or(Err(i18n::LOG_FAILED));
            let _ = this.update(cx, |view, cx| {
                view.stats.finished = Some(result);
                cx.notify();
            });
        });
        let list = ListState::new(0, ListAlignment::Top, px(120.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            wrap_lines,
            buffer: Buffer::default(),
            filter,
            list,
            horizontal: ScrollHandle::new(),
            grab: px(0.),
            stats: Stats::default(),
            tick: None,
            _reader: reader,
        }
    }
}

impl Render for LogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.stats.status();
        let reconnecting = status == i18n::LOG_RECONNECTING;
        if (self.stats.last.is_some() || reconnecting) && self.tick.is_none() {
            self.tick = Some(cx.spawn(async |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = this.update(cx, |view, cx| {
                    view.tick = None;
                    cx.notify();
                });
            }));
        }
        let settings = cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let lang = settings.language;
        let view = cx.entity();
        let wrap = self.wrap_lines;
        let content_width = if wrap {
            px(0.)
        } else {
            self.buffer.content_width(window)
        };
        let wrap_toggle = checkbox("wrap-lines", &colors, lang.get(i18n::WRAP_LINES), wrap)
            .text_xs()
            .on_click(cx.listener(|view, _, _, cx| {
                view.wrap_lines = !view.wrap_lines;
                view.horizontal.set_offset(point(px(0.), px(0.)));
                view.list.remeasure();
                cx.notify();
            }));
        let message = match self.stats.finished {
            Some(Err(error)) => Some((error, colors.error)),
            None if !reconnecting && self.buffer.lines.is_empty() => {
                Some((i18n::LOG_WAITING, colors.muted))
            }
            _ => None,
        };
        let mut status_label = lang.get(status).to_owned();
        if reconnecting && let Some(at) = self.stats.reconnecting.values().min() {
            let seconds = at
                .saturating_duration_since(Instant::now())
                .as_secs_f64()
                .ceil() as u64;
            if seconds > 0 {
                status_label.push_str(&format!(" {seconds} {}", lang.get(i18n::SECONDS)));
            }
        }
        let color = match status {
            i18n::LOG_LIVE => rgb(0x24a574),
            i18n::LOG_RECONNECTING => colors.accent,
            i18n::LOG_ERROR => colors.error,
            _ => colors.muted,
        };
        let age = self.stats.last.map_or_else(
            || "—".to_owned(),
            |last| {
                format!(
                    "{} {}",
                    last.elapsed().as_secs(),
                    lang.get(i18n::SECONDS_AGO)
                )
            },
        );
        let metric = |icon: &'static [u8], label: Text, value: String| {
            div()
                .id(lang.get(label))
                .aria_label(format!("{}: {value}", lang.get(label)))
                .tooltip(move |_, cx| cx.new(|_| super::TextTip(lang.get(label).into())).into())
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .child(svg().data(icon).size(px(16.)).text_color(colors.muted))
                .child(value)
        };
        let metrics = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_3()
            .text_xs()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(color.opacity(0.15))
                    .child(div().size(px(8.)).rounded_full().bg(color))
                    .child(status_label),
            )
            .child(div().flex_1())
            .child(metric(
                include_bytes!("../../assets/icons/reconnect.svg"),
                i18n::LOG_RECONNECTS,
                self.stats.reconnects.to_string(),
            ))
            .child(metric(
                include_bytes!("../../assets/icons/received.svg"),
                i18n::LOG_RECEIVED,
                self.stats.size(lang),
            ))
            .child(metric(
                include_bytes!("../../assets/icons/lines.svg"),
                i18n::LOG_LINES,
                self.stats.lines.to_string(),
            ))
            .child(metric(
                include_bytes!("../../assets/icons/clock.svg"),
                i18n::LOG_LAST,
                age,
            ))
            .child(metric(
                include_bytes!("../../assets/icons/visible.svg"),
                i18n::LOG_VISIBLE,
                format!(
                    "{} / {}",
                    self.buffer.visible.len(),
                    self.buffer.lines.len()
                ),
            ));
        let invalid = matches!(self.buffer.query, Query::Invalid(_));
        let filter = div()
            .flex()
            .items_center()
            .gap_2()
            .text_xs()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(30.))
                    .rounded_md()
                    .bg(colors.background)
                    .border_1()
                    .border_color(if invalid { colors.error } else { colors.border })
                    .child(self.filter.clone()),
            )
            .when(!matches!(self.buffer.query, Query::Any), |row| {
                row.child(
                    button("reset-log-filter", &colors, lang.get(i18n::RESET))
                        .size(px(26.))
                        .child("×")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.filter.update(cx, |input, cx| input.clear(window, cx));
                        })),
                )
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_1()
                    .p_2()
                    .bg(colors.panel)
                    .border_b_1()
                    .border_color(colors.border)
                    .child(div().flex().child(wrap_toggle))
                    .child(filter)
                    .child(metrics)
                    .when(invalid, |panel| {
                        panel.child(
                            div()
                                .text_xs()
                                .text_color(colors.error)
                                .child(lang.get(i18n::INVALID_REGEX)),
                        )
                    })
                    .when(
                        !invalid && self.buffer.visible.is_empty() && !self.buffer.lines.is_empty(),
                        |panel| {
                            panel.child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(lang.get(i18n::NO_MATCHES)),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .id("log-viewport")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .mx_2()
                    .my_1()
                    .when(!wrap, |viewport| {
                        viewport
                            .overflow_x_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&self.horizontal)
                    })
                    .child(
                        list(self.list.clone(), move |index, _, cx| {
                            div()
                                .min_h(px(18.))
                                .w_full()
                                .font_family(LOG_FONT)
                                .text_size(gpui::rems(LOG_SIZE))
                                .line_height(px(18.))
                                .when(wrap, |row| row.whitespace_normal())
                                .when(!wrap, |row| row.whitespace_nowrap())
                                .child(view.read(cx).buffer.visible_line(index).clone())
                                .into_any_element()
                        })
                        .h_full()
                        .flex_none()
                        .when(wrap, |list| list.w_full())
                        .when(!wrap, |list| list.w(content_width).min_w_full()),
                    ),
            )
            .when(!wrap, |panel| {
                panel.child(
                    super::scrollbar::scrollbar(
                        &self.horizontal,
                        gpui::Axis::Horizontal,
                        lang.get(i18n::LOG_SCROLL),
                        &colors,
                        |view| &mut view.grab,
                        cx,
                    )
                    .mx_2(),
                )
            })
            .when_some(message, |panel, (message, color)| {
                panel.child(
                    div()
                        .p_2()
                        .text_sm()
                        .text_color(color)
                        .child(lang.get(message)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_streams_and_finite_sources_have_distinct_states() {
        let mut stats = Stats::default();
        assert_eq!(stats.status(), i18n::LOADING);
        assert_eq!(stats.size(Language::Ru), "0 Б");
        stats.receive(LogEvent::Following);
        assert_eq!(stats.status(), i18n::LOG_LIVE);
        assert_eq!(stats.last, None);
        stats.receive(LogEvent::Notice("[sidecar] unavailable".into()));
        assert_eq!((stats.bytes, stats.lines, stats.last), (0, 0, None));
        stats.finished = Some(Ok(()));
        assert_eq!(stats.status(), i18n::LOG_ENDED);
        stats.finished = Some(Err(i18n::LOG_FAILED));
        assert_eq!(stats.status(), i18n::LOG_ERROR);
        let mut file = Stats::default();
        file.receive(LogEvent::line("test".into(), 5));
        file.finished = Some(Ok(()));
        assert_eq!(file.status(), i18n::LOG_LOADED);
    }

    #[test]
    fn reconnects_are_counted_per_attempt_and_tracked_per_source() {
        let mut stats = Stats::default();
        stats.receive(LogEvent::Following);
        stats.receive(LogEvent::line("ready".into(), 6));
        let last = stats.last;
        for source in ["web", "proxy"] {
            stats.receive(LogEvent::ReconnectAt {
                source: source.into(),
                at: Instant::now(),
            });
        }
        assert_eq!(stats.reconnects, 0);
        for source in ["web", "proxy"] {
            assert_eq!(stats.status(), i18n::LOG_RECONNECTING);
            stats.receive(LogEvent::ReconnectAttempt);
            stats.receive(LogEvent::ReconnectDone(source.into()));
            stats.receive(LogEvent::Following);
        }
        assert_eq!(stats.status(), i18n::LOG_LIVE);
        assert_eq!(stats.reconnects, 2);
        assert_eq!((stats.bytes, stats.lines, stats.last), (6, 1, last));
    }

    #[test]
    fn totals_and_last_receipt_ignore_prefixes_filters_and_eviction() {
        let mut stats = Stats::default();
        let mut buffer = Buffer::default();
        let received = Instant::now();
        let newer = received + Duration::from_secs(2);
        for (time, size) in [(newer, 1536), (received, 1_048_576)] {
            let event = LogEvent::Line {
                text: "[web] clipped…".into(),
                bytes: size,
                received: time,
            };
            buffer.append(stats.receive(event).into_iter());
            if time == newer {
                assert_eq!(stats.size(Language::En), "1.5 KiB");
                buffer.filter("other");
            }
        }
        assert_eq!(stats.last, Some(newer));
        assert_eq!(stats.size(Language::Ru), "1.00 МиБ");
        buffer.append((0..MAX_LINES).filter_map(|_| stats.receive(LogEvent::line("x".into(), 2))));
        assert!(buffer.visible.is_empty());
        assert_eq!(buffer.lines.len(), MAX_LINES);
        assert_eq!(stats.lines, MAX_LINES as u64 + 2);
        assert_eq!(stats.bytes, 1_048_576 + 1536 + MAX_LINES as u64 * 2);
    }

    #[test]
    fn regex_applies_to_buffered_and_new_lines_during_eviction() {
        let mut buffer = Buffer::default();
        buffer.append((0..MAX_LINES).map(|i| format!("line {i}")));
        buffer.filter(r"^line (0|2|5000)$");
        assert_eq!(buffer.visible.len(), 2);
        assert_eq!(
            buffer.append(["line 5000".into(), "skip".into()].into_iter()),
            1
        );
        assert_eq!(buffer.visible_line(0).as_ref(), "line 2");
        assert_eq!(buffer.visible_line(1).as_ref(), "line 5000");
        buffer.filter("[");
        assert!(matches!(buffer.query, Query::Invalid(i18n::INVALID_REGEX)));
        buffer.append(std::iter::once("new".into()));
        assert!(buffer.visible.is_empty());
        buffer.filter("");
        assert_eq!(buffer.visible.len(), MAX_LINES);
        assert_eq!(buffer.visible_line(MAX_LINES - 1).as_ref(), "new");
    }

    #[test]
    fn keeps_only_the_latest_lines_within_both_limits() {
        let mut buffer = Buffer::default();
        assert_eq!(buffer.append((0..MAX_LINES + 3).map(|i| i.to_string())), 3);
        assert_eq!(buffer.lines.front().unwrap().as_ref(), "3");
        buffer.append(["x".repeat(MAX_BYTES), "end".into()].into_iter());
        assert_eq!(buffer.lines.len(), 1);
        assert_eq!(buffer.lines[0].as_ref(), "end");
        assert_eq!(buffer.bytes, 3);
    }

    #[test]
    fn dropping_the_reader_cancels_even_a_silent_generator() {
        struct Generator {
            _alive: mpsc::Sender<()>,
        }
        #[async_trait::async_trait]
        impl LogSource for Generator {
            async fn stream(&self, lines: mpsc::Sender<LogEvent>) -> Result<()> {
                lines.send(LogEvent::line("hello".into(), 5)).await.unwrap();
                std::future::pending().await
            }
        }
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (alive, mut stopped) = mpsc::channel(1);
            let choices = ["web", "api"].map(|name| crate::core::LogChoice {
                name: name.into(),
                source: Arc::new(Generator {
                    _alive: alive.clone(),
                }),
            });
            drop(alive);
            let (_, source) =
                crate::core::combine_logs("pod", choices.into(), i18n::Language::En).unwrap();
            let (worker, mut lines) = Worker::start(&Handle::current(), source);
            let mut ready = [lines.recv().await.unwrap(), lines.recv().await.unwrap()].map(
                |event| match event {
                    LogEvent::Line { text, .. } => text,
                    other => panic!("unexpected event: {other:?}"),
                },
            );
            ready.sort();
            assert_eq!(ready, ["[api] hello", "[web] hello"]);
            drop(worker);
            assert!(
                tokio::time::timeout(Duration::from_secs(2), lines.recv())
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                tokio::time::timeout(Duration::from_secs(2), stopped.recv())
                    .await
                    .unwrap()
                    .is_none()
            );
        });
    }
}
