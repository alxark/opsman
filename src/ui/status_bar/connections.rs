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
        .child(format!("{}: {active}", lang.get(i18n::ACTIVE)))
}
