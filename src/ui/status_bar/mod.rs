mod connections;
mod memory;

use gpui::{App, Entity, Role, div, prelude::*, px};

use super::{Branch, Palette};
use crate::i18n::{self, Language};
use memory::Memory;

pub(super) struct StatusBar {
    memory: Entity<Memory>,
}

impl StatusBar {
    pub fn new(cx: &mut App) -> Self {
        Self {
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
            .child(connections::render(branches, lang))
            .child(div().flex_1())
            .child(self.memory.clone())
    }
}
