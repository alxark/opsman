use std::sync::Arc;

use gpui::{Context, Entity, FocusHandle, Task, Window, div, prelude::*};
use tokio::{runtime::Handle, task::AbortHandle};

use super::{Palette, Settings, text_view::TextView};
use crate::{
    core::{Result, YamlSource},
    i18n,
};

pub(super) struct YamlTab {
    pub focus: FocusHandle,
    source: Arc<dyn YamlSource>,
    content: Option<Result<Entity<TextView>>>,
    request: Option<(AbortHandle, Task<()>)>,
}

impl YamlTab {
    pub fn new(source: Arc<dyn YamlSource>, runtime: &Handle, cx: &mut Context<Self>) -> Self {
        let mut tab = Self {
            focus: cx.focus_handle().tab_stop(true),
            source,
            content: None,
            request: None,
        };
        tab.refresh(runtime, cx);
        tab
    }

    pub fn refresh(&mut self, runtime: &Handle, cx: &mut Context<Self>) {
        if self.request.is_some() {
            return;
        }
        self.content = None;
        let source = self.source.clone();
        let worker = runtime.spawn(async move { source.load().await });
        let abort = worker.abort_handle();
        let task = cx.spawn(async move |this, cx| {
            let result = worker.await.unwrap_or(Err(i18n::YAML_FAILED));
            let _ = this.update(cx, |tab, cx| {
                tab.request = None;
                tab.content =
                    Some(result.map(|text| {
                        cx.new(|_| TextView::new("YAML".into(), text, tab.focus.clone()))
                    }));
                cx.notify();
            });
        });
        self.request = Some((abort, task));
        cx.notify();
    }
}

impl Drop for YamlTab {
    fn drop(&mut self) {
        if let Some((worker, _)) = &self.request {
            worker.abort();
        }
    }
}

impl Render for YamlTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let (message, color) = match &self.content {
            Some(Ok(view)) => return view.clone().into_any_element(),
            Some(Err(error)) => (*error, colors.error),
            None => (i18n::LOADING, colors.muted),
        };
        div()
            .id("yaml-status")
            .track_focus(&self.focus)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .text_color(color)
            .child(settings.language.get(message))
            .into_any_element()
    }
}
