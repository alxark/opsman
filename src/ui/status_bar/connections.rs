use gpui::{div, prelude::*};

use crate::i18n::{self, Language};
use crate::ui::{Branch, Status};

pub(super) fn render(branches: &[Branch], lang: Language) -> impl IntoElement {
    let active = branches
        .iter()
        .filter(|branch| matches!(branch.status, Status::Connected(_)))
        .count();
    div()
        .id("active-connections")
        .aria_label(format!("{}: {active}", lang.get(i18n::ACTIVE)))
        .child(active.to_string())
}
