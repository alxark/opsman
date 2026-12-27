use std::{collections::BTreeSet, f32::consts::TAU};

use gpui::{
    Context, Div, FontWeight, PathBuilder, Rgba, Role, canvas, div, point, prelude::*, px, rgb,
};

use super::{OverviewTab, Palette, card};
use crate::{
    core::Result,
    i18n::{self, Language, Text},
    ui::{filters::button, workspace::stacked_bar},
};

const GIB: f64 = 1_073_741_824.;

fn gauge(colors: &Palette, fraction: Option<f64>, color: Rgba) -> Div {
    let track = colors.border;
    let ratio = fraction.unwrap_or_default().clamp(0., 1.) as f32;
    let value = fraction.map_or_else(|| "—".to_owned(), |f| format!("{:.1}%", f * 100.));
    div()
        .relative()
        .size(px(86.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let radius = bounds.size.width / 2. - px(4.);
                    let top = point(center.x, center.y - radius);
                    let radii = point(radius, radius);
                    for (part, color) in [(1., track), (ratio, color)] {
                        if part == 0. {
                            continue;
                        }
                        let mut path = PathBuilder::stroke(px(7.));
                        path.move_to(top);
                        // A full SVG arc has identical endpoints and would be empty.
                        if part == 1. {
                            path.arc_to(
                                radii,
                                px(0.),
                                false,
                                true,
                                point(center.x, center.y + radius),
                            );
                            path.arc_to(radii, px(0.), false, true, top);
                        } else {
                            let (sin, cos) = (part * TAU).sin_cos();
                            path.arc_to(
                                radii,
                                px(0.),
                                part > 0.5,
                                true,
                                point(center.x + radius * sin, center.y - radius * cos),
                            );
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
}

fn ready_pods(counts: &[(Text, usize)]) -> (usize, usize) {
    let mut ready = 0;
    let mut active = 0;
    for &(state, n) in counts {
        if state == i18n::HEALTHY {
            ready += n;
        }
        if !matches!(state, i18n::SUCCEEDED | i18n::FAILED) {
            active += n;
        }
    }
    (ready, active)
}

fn status<T>(value: &Option<Result<T>>, lang: Language) -> &'static str {
    match value {
        None => lang.get(i18n::LOADING),
        Some(Err(error)) => lang.get(*error),
        Some(Ok(_)) => "—",
    }
}

impl OverviewTab {
    pub(super) fn updated(&self, lang: Language) -> String {
        if self.request.is_some() {
            lang.get(i18n::LOADING).to_owned()
        } else {
            self.updated
                .map(|t| format!("{} {} UTC", lang.get(i18n::UPDATED), t.strftime("%H:%M:%S")))
                .unwrap_or_default()
        }
    }

    pub(super) fn info(&self, colors: &Palette, lang: Language) -> Div {
        let entry = |label: &'static str, text: String| {
            div()
                .min_w_0()
                .flex()
                .gap_1()
                .child(div().text_color(colors.muted).child(label))
                .child(div().min_w_0().truncate().child(text))
        };
        let namespaces = match self.namespaces {
            Some(Ok(count)) => count.to_string(),
            _ => status(&self.namespaces, lang).into(),
        };
        let fields = div()
            .flex()
            .flex_wrap()
            .gap_x_4()
            .gap_y_1()
            .text_xs()
            .child(entry(
                "Kubernetes",
                self.version.clone().unwrap_or_else(|| "—".into()),
            ))
            .child(entry("API", self.endpoint.clone()))
            .child(entry(lang.get(i18n::NAMESPACES), namespaces));
        let fields = match &self.nodes {
            Some(Ok(nodes)) => {
                let join =
                    |set: &BTreeSet<String>| set.iter().cloned().collect::<Vec<_>>().join(", ");
                let cpu = nodes
                    .capacity
                    .cpu
                    .map_or_else(|| "—".into(), |n| format!("{n:.1}"));
                let memory = nodes
                    .capacity
                    .memory
                    .map_or_else(|| "—".into(), |n| format!("{:.1}", n / GIB));
                fields
                    .child(entry(
                        lang.get(i18n::CAPACITY),
                        format!("{cpu} CPU · {memory} GiB"),
                    ))
                    .child(entry(lang.get(i18n::ARCH), join(&nodes.architectures)))
                    .child(entry("Runtime", join(&nodes.runtimes)))
                    .child(entry("Kubelet", join(&nodes.kubelets)))
            }
            _ => fields,
        };
        card(colors)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lang.get(i18n::CLUSTER)),
                    )
                    .child(div().size(px(8.)).rounded_full().bg(rgb(0x24a574)))
                    .child(div().text_xs().child(lang.get(i18n::CONNECTED)))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(self.updated(lang)),
                    ),
            )
            .child(fields)
    }

    pub(super) fn gauges(&self, colors: &Palette, lang: Language, cx: &mut Context<Self>) -> Div {
        let stat = |title: &'static str, ratio: Option<f64>, detail: String, readiness: bool| {
            let color = match (readiness, ratio) {
                (_, None) => colors.muted,
                (true, Some(f)) if f <= 0.9 => colors.error,
                (true, Some(f)) if f < 1. => rgb(0xe4a11b),
                (false, Some(f)) if f >= 0.9 => colors.error,
                (false, Some(f)) if f >= 0.75 => rgb(0xe4a11b),
                _ => rgb(0x24a574),
            };
            card(colors)
                .flex_1()
                .min_w(px(144.))
                .items_center()
                .p_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(gauge(colors, ratio, color))
                .child(
                    div()
                        .text_xs()
                        .text_center()
                        .text_color(colors.muted)
                        .child(detail),
                )
        };
        let mut row = div().flex().flex_wrap().gap_2();
        for (title, memory) in [("CPU", false), (lang.get(i18n::CLUSTER_MEMORY), true)] {
            let data = match (&self.usage, &self.nodes) {
                (Some(Ok(usage)), Some(Ok(nodes))) if memory => {
                    usage.memory.zip(nodes.allocatable.memory)
                }
                (Some(Ok(usage)), Some(Ok(nodes))) => usage.cpu.zip(nodes.allocatable.cpu),
                _ => None,
            };
            let (ratio, detail) = if let Some((used, total)) = data.filter(|(_, t)| *t > 0.) {
                let numbers = if memory {
                    format!("{:.1} / {:.1} GiB", used / GIB, total / GIB)
                } else {
                    format!("{used:.2} / {total:.2}")
                };
                (
                    Some(used / total),
                    format!("{numbers}\n{}", lang.get(i18n::ALLOCATABLE)),
                )
            } else if matches!(self.usage, Some(Ok(_))) {
                (None, lang.get(i18n::METRICS_PARTIAL).to_owned())
            } else {
                (None, status(&self.usage, lang).to_owned())
            };
            row = row.child(stat(title, ratio, detail, false));
        }
        let Some(nodes) = self.node_kind else {
            return row;
        };
        let Some(pods) = self.workloads.iter().find(|row| row.kind.id == "pods") else {
            return row;
        };
        let pod_ready = pods
            .counts
            .as_ref()
            .map(|r| r.as_ref().map(|c| ready_pods(c)).map_err(|e| *e));
        let node_ready = self
            .nodes
            .as_ref()
            .map(|r| r.as_ref().map(|n| (n.ready, n.total)).map_err(|e| *e));
        for (id, kind, data) in [
            ("pods-ready", pods.kind, pod_ready),
            ("nodes-ready", nodes, node_ready),
        ] {
            let title = lang.get(kind.label);
            let (ratio, detail) = match data {
                Some(Ok((ready, total))) => (
                    (total > 0).then(|| ready as f64 / total as f64),
                    format!(
                        "{ready} / {total}\n{}",
                        lang.get(if kind == pods.kind {
                            i18n::POD_CONTAINERS_READY
                        } else {
                            i18n::READY_COUNT
                        })
                    ),
                ),
                _ => (None, status(&data, lang).into()),
            };
            row = row.child(
                stat(title, ratio, detail.clone(), true)
                    .id(id)
                    .role(Role::Button)
                    .aria_label(format!("{title}: {detail}"))
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.hover))
                    .focus_visible(|s| s.border_color(colors.accent))
                    .on_click(
                        cx.listener(move |tab, _, window, cx| tab.open_list(kind, window, cx)),
                    ),
            );
        }
        row
    }

    pub(super) fn workloads(
        &self,
        colors: &Palette,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Div {
        card(colors)
            .gap_1()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.get(i18n::WORKLOADS)),
            )
            .children(self.workloads.iter().map(|workload| {
                let kind = workload.kind;
                let title = lang.get(kind.label);
                let row = button(kind.id, colors, title)
                    .w_full()
                    .justify_start()
                    .gap_2()
                    .px_1()
                    .py_1()
                    .text_xs()
                    .child(
                        div()
                            .flex_none()
                            .w(px(90.))
                            .text_color(colors.accent)
                            .child(title),
                    )
                    .on_click(
                        cx.listener(move |tab, _, window, cx| tab.open_list(kind, window, cx)),
                    );
                if let Some(Ok(counts)) = &workload.counts {
                    let (bar, labels, total) = stacked_bar(colors, lang, counts);
                    row.child(div().flex_none().w(px(42.)).child(total.to_string()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w(px(90.)).child(bar))
                                .child(labels),
                        )
                } else {
                    row.child(
                        div()
                            .text_color(colors.muted)
                            .child(status(&workload.counts, lang)),
                    )
                }
            }))
    }
}

#[test]
fn pod_gauge_counts_only_active_pods() {
    assert_eq!(
        ready_pods(&[
            (i18n::HEALTHY, 8),
            (i18n::NOT_READY_COUNT, 1),
            (i18n::PENDING, 1),
            (i18n::SUCCEEDED, 25),
            (i18n::FAILED, 4)
        ]),
        (8, 10)
    );
    assert_eq!(ready_pods(&[(i18n::SUCCEEDED, 2)]), (0, 0));
}
