mod connections;
mod memory;
mod requests;
mod traffic;

use gpui::{App, Entity, Role, div, prelude::*, px, svg};

use super::{Branch, Palette};
use crate::core::RequestTracker;
use crate::i18n::{self, Language};
use memory::Memory;
use requests::Requests;
use traffic::TrafficView;

pub(super) struct StatusBar {
    requests: Entity<Requests>,
    traffic: Entity<TrafficView>,
    memory: Entity<Memory>,
}

impl StatusBar {
    pub fn new(tracker: RequestTracker, cx: &mut App) -> Self {
        Self {
            requests: cx.new(|cx| Requests::new(tracker.subscribe(), cx)),
            traffic: cx.new(|cx| TrafficView::new(tracker, cx)),
            memory: cx.new(Memory::new),
        }
    }

    pub fn render(
        &self,
        colors: &Palette,
        branches: &[Branch],
        lang: Language,
    ) -> impl IntoElement {
        div()
            .id("status-bar")
            .role(Role::Status)
            .aria_label(lang.get(i18n::STATUS_BAR))
            .flex()
            .flex_none()
            .items_center()
            .h(px(28.0))
            .px_4()
            .gap_4()
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.panel)
            .text_xs()
            .text_color(colors.muted)
            .child(
                widget(colors, include_bytes!("../../../assets/icons/tag.svg"))
                    .flex_1()
                    .child(env!("CARGO_PKG_VERSION")),
            )
            .child(self.requests.clone())
            .child(self.traffic.clone())
            .child(
                widget(
                    colors,
                    include_bytes!("../../../assets/icons/connections.svg"),
                )
                .child(connections::render(branches, lang)),
            )
            .child(
                widget(colors, include_bytes!("../../../assets/icons/memory.svg"))
                    .child(self.memory.clone()),
            )
    }
}

fn widget(colors: &Palette, icon: &'static [u8]) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(svg().data(icon).size(px(16.)).text_color(colors.muted))
}
