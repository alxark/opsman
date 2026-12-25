mod connections;
mod memory;
mod requests;

use gpui::{App, Entity, Role, div, prelude::*, px, svg};

use super::{Branch, Palette};
use crate::core::ActiveRequests;
use crate::i18n::{self, Language};
use memory::Memory;
use requests::Requests;

pub(super) struct StatusBar {
    requests: Entity<Requests>,
    memory: Entity<Memory>,
}

impl StatusBar {
    pub fn new(active: ActiveRequests, cx: &mut App) -> Self {
        Self {
            requests: cx.new(|cx| Requests::new(active, cx)),
            memory: cx.new(Memory::new),
        }
    }

    pub fn render(
        &self,
        colors: &Palette,
        branches: &[Branch],
        lang: Language,
    ) -> impl IntoElement {
        let widget = |icon: &'static [u8]| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(svg().data(icon).size(px(16.)).text_color(colors.muted))
        };
        div()
            .id("status-bar")
            .role(Role::Status)
            .aria_label(lang.get(i18n::STATUS_BAR))
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .h(px(28.0))
            .px_4()
            .gap_4()
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.panel)
            .text_xs()
            .text_color(colors.muted)
            .child(self.requests.clone())
            .child(
                widget(include_bytes!("../../../assets/icons/connections.svg"))
                    .child(connections::render(branches, lang)),
            )
            .child(
                widget(include_bytes!("../../../assets/icons/memory.svg"))
                    .child(self.memory.clone()),
            )
    }
}
