use std::time::Duration;

use gpui::{Context, Div, Entity, FontWeight, Task, Window, div, prelude::*, px};

use super::widget;
use crate::{
    core::{AccountTraffic, RequestTracker, Traffic},
    i18n::{self, Language},
    ui::{Palette, Settings},
};

pub(super) struct TrafficView {
    accounts: AccountTraffic,
    total: Traffic,
    _tick: Task<()>,
}

fn total(accounts: &AccountTraffic) -> Traffic {
    accounts.values().fold(Traffic::default(), |mut sum, t| {
        sum.completed += t.completed;
        sum.received += t.received;
        sum.sent += t.sent;
        sum
    })
}

impl TrafficView {
    pub fn new(tracker: RequestTracker, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let accounts = tracker.traffic();
                if this
                    .update(cx, |view, cx| {
                        if accounts != view.accounts {
                            view.total = total(&accounts);
                            view.accounts = accounts;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            accounts: AccountTraffic::default(),
            total: Traffic::default(),
            _tick: tick,
        }
    }
}

impl Render for TrafficView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let lang = settings.language;
        let view = cx.entity();
        let values = values(self.total, lang);
        div()
            .id("api-traffic")
            .flex()
            .items_center()
            .h_full()
            .gap_4()
            .aria_label(format!(
                "{}: {}, {}: {}, {}: {}",
                lang.get(i18n::COMPLETED_REQUESTS),
                values[0],
                lang.get(i18n::RECEIVED),
                values[1],
                lang.get(i18n::SENT),
                values[2]
            ))
            .child(
                widget(&colors, include_bytes!("../../../assets/icons/counter.svg"))
                    .child(values[0].clone()),
            )
            .child(
                widget(
                    &colors,
                    include_bytes!("../../../assets/icons/received.svg"),
                )
                .child(values[1].clone()),
            )
            .child(
                widget(&colors, include_bytes!("../../../assets/icons/sent.svg"))
                    .child(values[2].clone()),
            )
            .hoverable_tooltip(move |_, cx| {
                cx.new(|cx| {
                    cx.observe(&view, |_, _, cx| cx.notify()).detach();
                    TrafficTooltip(view.clone())
                })
                .into()
            })
    }
}

struct TrafficTooltip(Entity<TrafficView>);

fn values(traffic: Traffic, lang: Language) -> [String; 3] {
    [
        traffic.completed.to_string(),
        lang.bytes(traffic.received),
        lang.bytes(traffic.sent),
    ]
}

fn row(label: String, values: [String; 3]) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .py_1()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_ellipsis_middle()
                .child(label),
        )
        .children(
            values
                .into_iter()
                .map(|value| div().w(px(90.)).text_right().child(value)),
        )
}

impl Render for TrafficTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let lang = settings.language;
        let view = self.0.read(cx);
        div()
            .w(px(526.))
            .p_3()
            .rounded_md()
            .shadow_lg()
            .bg(colors.panel)
            .border_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.text)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.get(i18n::API_TRAFFIC)),
            )
            .child(
                row(
                    lang.get(i18n::ACCOUNT).into(),
                    [i18n::REQUESTS, i18n::RECEIVED, i18n::SENT].map(|text| lang.get(text).into()),
                )
                .text_color(colors.muted),
            )
            .child(
                div()
                    .id("traffic-accounts")
                    .max_h(px(210.))
                    .overflow_y_scroll()
                    .children(view.accounts.iter().map(|((provider, name), traffic)| {
                        row(format!("{provider} · {name}"), values(*traffic, lang))
                    })),
            )
            .child(
                row(lang.get(i18n::TOTAL).into(), values(view.total, lang))
                    .border_t_1()
                    .border_color(colors.border)
                    .font_weight(FontWeight::SEMIBOLD),
            )
    }
}

#[test]
fn totals_use_all_connections_and_binary_units() {
    let accounts = AccountTraffic::from([
        (
            ("one", "prod".into()),
            Traffic {
                completed: 2,
                received: 1_073_741_823,
                sent: 512,
            },
        ),
        (
            ("two", "prod".into()),
            Traffic {
                completed: 3,
                received: 1,
                sent: 512,
            },
        ),
    ]);
    assert_eq!(
        values(total(&accounts), Language::En),
        ["5", "1.00 GiB", "1.0 KiB"]
    );
    assert_eq!(
        values(Traffic::default(), Language::Ru),
        ["0", "0 Б", "0 Б"]
    );
}
