use gpui::{
    App, Bounds, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, PromptLevel, Role,
    TaskExt, WeakEntity, Window, WindowBounds, WindowOptions, div, prelude::*, px, size, svg,
};

use super::{
    Opsman, Palette, Settings,
    filters::{Input, button, switch},
    window_root,
};
use crate::{
    config::{self, ProfileChange, Profiles},
    core::Connection,
    i18n,
};

impl Opsman {
    fn display_name<'a>(&'a self, connection: &'a Connection) -> &'a str {
        self.profiles.display_name(
            connection.provider.id(),
            connection.provider.profile_name(&connection.name),
        )
    }

    pub(super) fn connection_label(&self, connection: &Connection) -> String {
        let name = connection.provider.profile_name(&connection.name);
        let suffix = connection.name.strip_prefix(name).unwrap_or_default();
        format!("{}{suffix}", self.display_name(connection))
    }

    pub(super) fn profile_hidden(&self, connection: &Connection) -> bool {
        self.profiles.hidden(
            connection.provider.id(),
            connection.provider.profile_name(&connection.name),
        )
    }
}

struct ProfilesWindow {
    owner: WeakEntity<Opsman>,
    focus: FocusHandle,
    selected: usize,
    editor: Option<Entity<Input>>,
}

pub(super) fn open(owner: WeakEntity<Opsman>, cx: &mut App) {
    if let Some(handle) = cx
        .windows()
        .iter()
        .find_map(|w| w.downcast::<ProfilesWindow>())
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let Some(app) = owner.upgrade() else { return };
    let bounds = Bounds::centered(None, size(px(760.), px(440.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(280.))),
            ..Default::default()
        },
        move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|cx| {
                cx.observe(&app, |_, _, cx| cx.notify()).detach();
                ProfilesWindow {
                    owner,
                    focus,
                    selected: 0,
                    editor: None,
                }
            })
        },
    )
    .detach_and_log_err(cx);
}

impl ProfilesWindow {
    fn finish_edit(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        if save {
            let value = editor.read(cx).text.clone();
            if !self.save(ProfileChange::DisplayName(value), window, cx) {
                return;
            }
        }
        self.editor = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn save(&mut self, change: ProfileChange, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let index = self.selected;
        let result = self.owner.update(cx, |app, cx| {
            let connection = &app.branches[index].connection;
            app.profiles = Profiles::save(
                connection.provider.id(),
                connection.provider.profile_name(&connection.name),
                change,
            )?;
            app.messages
                .retain(|message| *message != i18n::PROFILES_ERROR);
            cx.notify();
            Ok::<_, std::io::Error>(())
        });
        if let Ok(Err(error)) = result {
            let lang = cx.global::<Settings>().language;
            let _answer = window.prompt(
                PromptLevel::Warning,
                lang.get(i18n::UNSAVED),
                Some(&format!(
                    "~/.config/opsman/profiles.yaml: {}",
                    lang.get(config::error_message(&error))
                )),
                &["OK"],
                cx,
            );
            return false;
        }
        result.is_ok()
    }
}

impl Render for ProfilesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = *cx.global::<Settings>();
        let lang = settings.language;
        let colors = Palette::new(settings.theme);
        let title = lang.get(i18n::PROFILES);
        if window.window_title() != title {
            window.set_window_title(title);
        }
        let Some(owner) = self.owner.upgrade() else {
            window.remove_window();
            return div();
        };
        let app = owner.read(cx);
        let mut list = div()
            .id("profiles-list")
            .role(Role::ListBox)
            .aria_label(title)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2();
        for (index, branch) in app.branches.iter().enumerate() {
            let connection = &branch.connection;
            let active = index == self.selected;
            let hidden = app.profile_hidden(connection);
            let display = app.connection_label(connection);
            let label = if hidden {
                format!("{display} · {}", lang.get(i18n::HIDE_PROFILE))
            } else {
                display.clone()
            };
            list = list.child(
                button(("profile", index), &colors, label)
                    .role(Role::ListBoxOption)
                    .aria_selected(active)
                    .w_full()
                    .justify_start()
                    .gap_2()
                    .p_2()
                    .when(hidden, |row| row.text_color(colors.muted))
                    .when(active, |row| {
                        row.bg(colors.selection).text_color(colors.selected_text)
                    })
                    .child(
                        svg()
                            .data(connection.provider.icon())
                            .size(px(18.))
                            .flex_none()
                            .text_color(if active {
                                colors.selected_text
                            } else {
                                colors.accent
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(display),
                    )
                    .when(hidden, |row| row.child("◌"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.selected != index {
                            this.finish_edit(false, window, cx);
                        }
                        this.selected = index;
                        cx.notify();
                    })),
            );
        }
        let mut details = div().flex_1().min_w_0().flex().flex_col().p_5().gap_4();
        if let Some(branch) = app.branches.get(self.selected) {
            let connection = &branch.connection;
            let hidden = app.profile_hidden(connection);
            let name = app.display_name(connection).to_owned();
            let row = |label| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .min_h(px(50.))
                    .child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .text_color(colors.muted)
                            .child(lang.get(label)),
                    )
            };
            let name_row = row(i18n::DISPLAY_NAME)
                .border_b_1()
                .border_color(colors.border);
            let name_row = if let Some(editor) = &self.editor {
                name_row
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(32.))
                            .border_1()
                            .rounded_md()
                            .border_color(colors.accent)
                            .bg(colors.background)
                            .text_color(colors.text)
                            .child(editor.clone())
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "enter" {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    this.finish_edit(true, window, cx);
                                }
                            })),
                    )
                    .child(
                        button("save-name", &colors, lang.get(i18n::SAVE))
                            .size(px(28.))
                            .text_color(colors.accent)
                            .child("✓")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.finish_edit(true, window, cx)
                            })),
                    )
                    .child(
                        button("cancel-name", &colors, lang.get(i18n::CANCEL))
                            .size(px(28.))
                            .child("×")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.finish_edit(false, window, cx)
                            })),
                    )
            } else {
                name_row
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(name.clone()),
                    )
                    .child(
                        button("edit-name", &colors, lang.get(i18n::EDIT_NAME))
                            .size(px(28.))
                            .child(
                                svg()
                                    .data(include_bytes!("../../assets/icons/edit.svg").as_slice())
                                    .size(px(16.))
                                    .text_color(colors.accent),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let editor = cx.new(|cx| {
                                    Input::new(i18n::DISPLAY_NAME, i18n::ORIGINAL_NAME, cx)
                                        .with_selected_text(name.clone())
                                });
                                window.focus(&editor.read(cx).focus.clone(), cx);
                                this.editor = Some(editor);
                                cx.notify();
                            })),
                    )
            };
            details = details
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .text_ellipsis_middle()
                        .child(connection.name.clone()),
                )
                .child(
                    div()
                        .border_1()
                        .border_color(colors.border)
                        .rounded_md()
                        .bg(colors.panel)
                        .child(name_row)
                        .child(
                            row(i18n::HIDE_PROFILE).justify_between().child(
                                switch(
                                    "profile-hidden",
                                    &colors,
                                    lang.get(i18n::HIDE_PROFILE),
                                    hidden,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.save(ProfileChange::Hidden(!hidden), window, cx);
                                    },
                                )),
                            ),
                        ),
                );
        } else {
            details = details.child(
                lang.get(
                    app.messages
                        .first()
                        .copied()
                        .unwrap_or(i18n::NO_CONNECTIONS),
                ),
            );
        }
        let add = lang.get(i18n::ADD_PROFILE);
        window_root(&self.focus, lang)
            .key_context("ProfilesWindow")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if this.editor.is_some() {
                        this.finish_edit(false, window, cx);
                    } else {
                        window.remove_window();
                    }
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .bg(colors.background)
            .text_sm()
            .text_color(colors.text)
            .child(
                div()
                    .w(px(288.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .bg(colors.panel)
                    .border_r_1()
                    .border_color(colors.border)
                    .child(list)
                    .child(
                        div()
                            .id("add-profile")
                            .role(Role::Button)
                            .aria_label(add)
                            .aria_description(lang.get(i18n::NOT_YET_AVAILABLE))
                            .flex_none()
                            .border_t_1()
                            .border_color(colors.border)
                            .p_3()
                            .text_color(colors.muted)
                            .child(format!("＋ {add}")),
                    ),
            )
            .child(details)
    }
}
