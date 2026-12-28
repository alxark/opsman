use std::collections::{BTreeMap, BTreeSet};

use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px};

use super::{OverviewTab, Palette, card};
use crate::{
    core::{
        ResourceKind, Result,
        overview::{ClaimTotals, Claims, Class, Volumes},
    },
    i18n::{self, Language, Text},
    ui::{
        filters::{Preset, button},
        workspace::{state_color, truncated},
    },
};

type Section<T> = Option<(ResourceKind, Result<T>)>;

#[derive(Default)]
pub(super) struct Storage {
    namespace: Option<String>,
    claims: Section<Claims>,
    pub volumes: Section<Volumes>,
    pub classes: Section<BTreeMap<String, Class>>,
    namespace_limit: usize,
    namespaces: Vec<String>,
}

fn size(lang: Language, bytes: Option<f64>) -> String {
    match bytes {
        None => "—".into(),
        Some(n) if n >= 1024_f64.powi(5) => {
            format!("{:.2} {}", n / 1024_f64.powi(5), lang.get(i18n::PIB))
        }
        Some(n) if n >= 1024_f64.powi(4) => {
            format!("{:.2} {}", n / 1024_f64.powi(4), lang.get(i18n::TIB))
        }
        Some(n) => lang.bytes(n.round() as u64),
    }
}

fn heading(title: impl Into<gpui::SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(title.into())
}

fn message<T>(section: &Section<T>, lang: Language) -> &'static str {
    match section {
        Some((_, Err(error))) => lang.get(*error),
        None => lang.get(i18n::LOADING),
        _ => "—",
    }
}

fn filtered(
    colors: &Palette,
    kind: ResourceKind,
    id: impl Into<gpui::ElementId>,
    label: String,
    preset: Preset,
    cx: &Context<OverviewTab>,
) -> Stateful<Div> {
    button(id, colors, label.clone())
        .text_xs()
        .text_color(colors.accent)
        .px_1()
        .py_1()
        .child(truncated(0, label))
        .on_click(cx.listener(move |tab, _, window, cx| {
            let _ = tab.owner.update(cx, |app, cx| {
                app.open_filtered(tab.index, kind, preset.clone(), window, cx);
            });
        }))
}

fn object_link(
    colors: &Palette,
    kind: ResourceKind,
    index: usize,
    path: String,
    label: String,
    cx: &Context<OverviewTab>,
) -> Stateful<Div> {
    button((kind.id, index), colors, path.clone())
        .min_w_0()
        .justify_start()
        .text_color(colors.accent)
        .child(truncated(0, format!("{label} ↗")))
        .on_click(cx.listener(move |tab, _, window, cx| {
            let _ = tab.owner.update(cx, |app, cx| {
                app.open_object(kind, path.clone(), window, cx)
            });
        }))
}

fn states(
    kind: ResourceKind,
    counts: &[(Text, usize)],
    colors: &Palette,
    lang: Language,
    cx: &Context<OverviewTab>,
) -> Stateful<Div> {
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    div()
        .id(kind.id)
        .flex()
        .flex_wrap()
        .gap_1()
        .child(filtered(
            colors,
            kind,
            "total",
            format!("{}: {total}", lang.get(i18n::TOTAL)),
            Preset::All,
            cx,
        ))
        .children(counts.iter().enumerate().map(|(i, &(state, n))| {
            let color = state_color(colors, state);
            filtered(
                colors,
                kind,
                ("phase", i),
                format!("{}: {n}", lang.get(state)),
                Preset::Status(state),
                cx,
            )
            .bg(color.opacity(0.15))
            .text_color(colors.text)
        }))
}

fn amounts(count: String, requested: String, allocated: String) -> Div {
    div()
        .flex()
        .flex_none()
        .gap_2()
        .text_xs()
        .child(div().w(px(52.)).text_right().child(count))
        .child(div().w(px(100.)).text_right().child(requested))
        .child(div().w(px(100.)).text_right().child(allocated))
}

fn totals(lang: Language, data: Option<&ClaimTotals>) -> Div {
    match data {
        Some(t) => amounts(
            t.count.to_string(),
            size(lang, t.requested),
            size(lang, t.allocated),
        ),
        None => amounts("—".into(), "—".into(), "—".into()),
    }
}

impl Storage {
    pub(super) fn set_claims(&mut self, kind: ResourceKind, result: Result<Claims>) {
        if self.namespace.is_none()
            && let Ok(data) = &result
        {
            let mut rows: Vec<_> = data.namespaces.iter().collect();
            rows.sort_by(|(_, a), (_, b)| {
                b.allocated
                    .partial_cmp(&a.allocated)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            self.namespaces = rows.into_iter().map(|(name, _)| name.clone()).collect();
        }
        self.claims = Some((kind, result));
    }

    pub(super) fn new(namespace: Option<String>) -> Self {
        Self {
            namespace,
            namespace_limit: 10,
            ..Default::default()
        }
    }

    fn groups(
        &self,
        classes: bool,
        colors: &Palette,
        lang: Language,
        cx: &Context<OverviewTab>,
    ) -> Div {
        let label = if classes {
            i18n::STORAGE_CLASS
        } else {
            i18n::NAMESPACE
        };
        let claims = self
            .claims
            .as_ref()
            .and_then(|(kind, data)| data.as_ref().ok().map(|data| (*kind, data)));
        let groups = claims.map(|(_, data)| {
            if classes {
                &data.classes
            } else {
                &data.namespaces
            }
        });
        let mut keys = BTreeSet::new();
        if classes && let Some(groups) = groups {
            keys.extend(groups.keys());
        }
        let mut panel = card(colors).gap_1();
        let scope = self
            .namespace
            .as_deref()
            .unwrap_or(lang.get(i18n::ALL_NAMESPACES));
        if classes {
            panel = panel.child(heading(format!(
                "{} · {}  /  PVC · {scope}",
                lang.get(i18n::STORAGE_CLASSES),
                lang.get(i18n::CLUSTER)
            )));
            if let Some((_, Ok(items))) = &self.classes {
                keys.extend(items.keys());
                if items.values().filter(|item| item.default).count() > 1 {
                    panel = panel.child(
                        div()
                            .text_color(colors.error)
                            .child(lang.get(i18n::MULTIPLE_DEFAULTS)),
                    );
                }
            } else {
                panel = panel.child(div().text_xs().child(message(&self.classes, lang)));
            }
        } else {
            panel = panel.child(heading(lang.get(i18n::NAMESPACES)));
        }
        let mut table = div().min_w(px(if classes { 620. } else { 440. })).text_xs();
        let cell = |text: String| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_ellipsis_middle()
                .child(text)
        };
        table = table.child(
            div()
                .flex()
                .gap_2()
                .text_color(colors.muted)
                .child(cell(lang.get(label).into()))
                .when(classes, |row| {
                    row.child(cell(lang.get(i18n::PROVISIONER).into()))
                })
                .child(amounts(
                    "PVC".into(),
                    lang.get(i18n::REQUESTED).into(),
                    lang.get(i18n::ALLOCATED).into(),
                )),
        );
        let names = if classes {
            keys.into_iter().collect::<Vec<_>>()
        } else {
            self.namespaces.iter().take(self.namespace_limit).collect()
        };
        for (i, name) in names.into_iter().enumerate() {
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(colors.row_border);
            row = if let Some((kind, _)) = claims {
                row.child(
                    filtered(
                        colors,
                        kind,
                        ("group", i),
                        name.clone(),
                        Preset::Exact(label, name.clone()),
                        cx,
                    )
                    .flex_1()
                    .min_w_0()
                    .justify_start(),
                )
            } else {
                row.child(cell(name.clone()))
            };
            if classes {
                if let Some((kind, Ok(items))) = &self.classes
                    && let Some(item) = items.get(name)
                {
                    let provider = if item.default {
                        format!("★ {}", item.provisioner)
                    } else {
                        item.provisioner.clone()
                    };
                    row = row
                        .child(object_link(colors, *kind, i, name.clone(), provider, cx).flex_1());
                } else {
                    row = row.child(cell("—".into()));
                }
            }
            let zero = ClaimTotals::default();
            table =
                table.child(row.child(totals(lang, groups.map(|g| g.get(name).unwrap_or(&zero)))));
        }
        let id = if classes {
            "storage-classes"
        } else {
            "storage-namespaces"
        };
        panel = panel.child(
            div()
                .id(id)
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(table),
        );
        if !classes && self.namespaces.len() > self.namespace_limit {
            let more = lang.get(i18n::SHOW_MORE);
            panel = panel.child(
                button("more-namespaces", colors, more)
                    .text_xs()
                    .child(more)
                    .on_click(cx.listener(|tab, _, _, cx| {
                        if let Some(storage) = &mut tab.storage {
                            storage.namespace_limit += 50;
                            cx.notify();
                        }
                    })),
            );
        }
        panel
    }

    pub(super) fn cards(
        &self,
        body: Div,
        updated: String,
        colors: &Palette,
        lang: Language,
        cx: &Context<OverviewTab>,
    ) -> Div {
        let scope = self
            .namespace
            .as_deref()
            .unwrap_or(lang.get(i18n::ALL_NAMESPACES));
        let info = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .justify_between()
            .text_xs()
            .text_color(colors.muted)
            .child(lang.get(i18n::STORAGE_CAPACITY_HINT))
            .child(updated);
        let metric = |label: Text, value| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted)
                        .child(lang.get(label)),
                )
                .child(heading(size(lang, value)))
        };
        let mut pvc = card(colors)
            .flex_1()
            .min_w(px(280.))
            .child(heading(format!("PVC · {scope}")));
        if let Some((kind, Ok(data))) = &self.claims {
            pvc = pvc
                .child(metric(i18n::REQUESTED, data.totals.requested))
                .child(metric(i18n::BOUND_CAPACITY, data.totals.allocated))
                .child(states(*kind, &data.counts, colors, lang, cx));
            if data.pending_over_10m > 0 {
                pvc = pvc.child(
                    filtered(
                        colors,
                        *kind,
                        "pending-over-10m",
                        format!(
                            "{}: {}",
                            lang.get(i18n::PENDING_CLAIMS),
                            data.pending_over_10m
                        ),
                        Preset::PendingBefore(data.pending_before),
                        cx,
                    )
                    .justify_start()
                    .text_color(colors.error),
                );
            }
        } else {
            pvc = pvc.child(message(&self.claims, lang));
        }
        let mut pv = card(colors)
            .flex_1()
            .min_w(px(280.))
            .child(heading(format!("PV · {}", lang.get(i18n::CLUSTER))));
        if let Some((kind, Ok(data))) = &self.volumes {
            pv = pv
                .child(metric(i18n::AVAILABLE_CAPACITY, data.available))
                .child(states(*kind, &data.counts, colors, lang, cx));
            if data.retained > 0 {
                pv = pv.child(
                    filtered(
                        colors,
                        *kind,
                        "retained",
                        format!("{}: {}", lang.get(i18n::RETAINED_VOLUMES), data.retained),
                        Preset::Retained,
                        cx,
                    )
                    .justify_start(),
                );
            }
        } else {
            pv = pv.child(message(&self.volumes, lang));
        }
        let mut body = body
            .child(info)
            .child(div().flex().flex_wrap().gap_2().child(pvc).child(pv))
            .child(self.groups(true, colors, lang, cx));
        if !self.namespaces.is_empty() {
            body = body.child(self.groups(false, colors, lang, cx));
        }
        if let Some((kind, Ok(data))) = &self.volumes
            && !data.largest.is_empty()
        {
            let kind = *kind;
            let mut largest = card(colors).gap_1().child(heading(format!(
                "{} · {}",
                lang.get(i18n::LARGEST_VOLUMES),
                lang.get(i18n::CLUSTER)
            )));
            for (i, (name, bytes)) in data.largest.iter().enumerate() {
                largest = largest.child(
                    object_link(colors, kind, i, name.clone(), name.clone(), cx)
                        .justify_between()
                        .gap_2()
                        .text_xs()
                        .py_1()
                        .child(
                            div()
                                .flex_none()
                                .text_color(colors.text)
                                .child(size(lang, Some(*bytes))),
                        ),
                );
            }
            body = body.child(largest);
        }
        body
    }
}
