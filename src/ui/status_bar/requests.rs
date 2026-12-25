use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Context, Entity, FontWeight, Task, TimedTransformation, Transformation, Window, div,
    prelude::*, px, rgb, svg,
};

use crate::core::{ActiveRequests, ApiRequest};
use crate::i18n;
use crate::ui::{Palette, Settings};

pub(super) struct Requests {
    active: Vec<Arc<ApiRequest>>,
    _events: Task<()>,
}

impl Requests {
    pub fn new(mut events: ActiveRequests, cx: &mut Context<Self>) -> Self {
        let active = events.borrow_and_update().clone();
        let task = cx.spawn(async move |this, cx| {
            while events.changed().await.is_ok() {
                let result = this.update(cx, |this, cx| {
                    this.active = events.borrow_and_update().clone();
                    cx.notify();
                });
                if result.is_err() {
                    break;
                }
            }
        });
        Self {
            active,
            _events: task,
        }
    }
}

impl Render for Requests {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let count = self.active.len();
        let color = if count == 0 {
            colors.muted
        } else {
            colors.accent
        };
        let requests = cx.entity();
        div()
            .id("active-requests")
            .aria_label(format!(
                "{}: {count}",
                settings.language.get(i18n::ACTIVE_REQUESTS)
            ))
            .flex()
            .items_center()
            .gap_1()
            .text_color(color)
            .child(
                svg()
                    .data(include_bytes!("../../../assets/icons/clock.svg").as_slice())
                    .size(px(16.))
                    .text_color(color)
                    .when(count > 0, |icon| {
                        icon.with_timed_transformation(
                            TimedTransformation::rotation(
                                Duration::from_secs(3),
                                Transformation::default(),
                            )
                            .with_max_fps(12.),
                        )
                    }),
            )
            .child(count.to_string())
            .hoverable_tooltip(move |_, cx| {
                cx.new(|cx| {
                    cx.observe(&requests, |_, _, cx| cx.notify()).detach();
                    RequestTooltip {
                        requests: requests.clone(),
                        tick: None,
                    }
                })
                .into()
            })
    }
}

fn groups(active: &[Arc<ApiRequest>]) -> BTreeMap<(&str, &str, &str), (usize, Instant)> {
    let mut groups = BTreeMap::new();
    for request in active {
        let key = (
            request.provider,
            request.connection.as_ref(),
            request.operation.as_str(),
        );
        let (count, oldest) = groups.entry(key).or_insert((0, request.started));
        *count += 1;
        *oldest = (*oldest).min(request.started);
    }
    groups
}

struct RequestTooltip {
    requests: Entity<Requests>,
    tick: Option<Task<()>>,
}

impl Render for RequestTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = &self.requests.read(cx).active;
        // Only the visible elapsed times need a clock; request updates come from events.
        if active.is_empty() {
            self.tick = None;
        } else if self.tick.is_none() {
            self.tick = Some(cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
        let settings = cx.global::<Settings>();
        let lang = settings.language;
        let colors = Palette::new(settings.theme);
        let mut panel = div()
            .id("request-details")
            .w(px(320.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .p_3()
            .rounded_md()
            .shadow_lg()
            .bg(colors.panel)
            .border_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.text)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                "{}: {}",
                lang.get(i18n::ACTIVE_REQUESTS),
                active.len()
            )));
        let mut last = None;
        for ((provider, connection, operation), (count, oldest)) in groups(active) {
            if last != Some((provider, connection)) {
                last = Some((provider, connection));
                panel = panel.child(
                    div()
                        .mt_2()
                        .truncate()
                        .text_ellipsis_middle()
                        .text_color(colors.accent)
                        .child(format!("{provider} · {connection}")),
                );
            }
            let age = oldest.elapsed();
            let color = match age.as_secs() {
                30.. => colors.error,
                5.. => rgb(0xe4a11b),
                _ => colors.muted,
            };
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(operation.to_owned()),
                    )
                    .child(format!("×{count}"))
                    .child(div().text_color(color).child(format!(
                        "{:.1} {}",
                        age.as_secs_f32(),
                        lang.get(i18n::SECONDS)
                    ))),
            );
        }
        panel
    }
}

#[test]
fn groups_keep_the_oldest_start_per_provider_connection_and_operation() {
    let start = Instant::now();
    let request = |provider, connection: &str, operation: &str, seconds| {
        Arc::new(ApiRequest {
            provider,
            connection: connection.into(),
            operation: operation.into(),
            started: start + Duration::from_secs(seconds),
        })
    };
    let active = [
        request("one", "prod", "LIST", 2),
        request("one", "prod", "LIST", 1),
        request("one", "stage", "LIST", 0),
        request("two", "prod", "LIST", 0),
        request("one", "prod", "GET", 0),
    ];
    let grouped = groups(&active);
    assert_eq!(grouped.len(), 4);
    assert_eq!(grouped[&("one", "prod", "LIST")], (2, active[1].started));
}
