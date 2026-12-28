use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, Menu, MenuItem, Role,
    SharedString, TaskExt, Toggled, Window, WindowBounds, WindowOptions, anchored, deferred, div,
    point, prelude::*, px, size, svg,
};

use super::{
    Palette, Settings,
    filters::{button, filter_popup},
    language_menu, layout_menu, tabs_menu, theme_menu, window_root,
};
use crate::i18n::{self, Text};

pub(super) fn open(cx: &mut App) {
    if let Some(handle) = cx
        .windows()
        .iter()
        .find_map(|w| w.downcast::<SettingsWindow>())
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }

    let bounds = Bounds::centered(None, size(px(800.), px(380.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(320.))),
            ..Default::default()
        },
        |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|_| SettingsWindow {
                focus,
                page: Page::Appearance,
                language_open: false,
            })
        },
    )
    .detach_and_log_err(cx);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Appearance,
    Workspace,
}

impl Page {
    fn icon(self) -> &'static [u8] {
        match self {
            Self::Appearance => include_bytes!("../../assets/icons/palette.svg"),
            Self::Workspace => include_bytes!("../../assets/icons/workspace.svg"),
        }
    }

    fn title(self) -> Text {
        match self {
            Self::Appearance => i18n::APPEARANCE,
            Self::Workspace => i18n::WORKSPACE,
        }
    }

    fn rows(self) -> [Row; 2] {
        match self {
            Self::Appearance => [Row::Theme, Row::Language],
            Self::Workspace => [Row::Layout, Row::Tabs],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Theme,
    Language,
    Layout,
    Tabs,
}

impl Row {
    fn menu(self, settings: Settings) -> (Menu, Text) {
        let lang = settings.language;
        match self {
            Self::Theme => (theme_menu(settings.theme, lang), i18n::THEME_HINT),
            Self::Language => (language_menu(lang), i18n::LANGUAGE_HINT),
            Self::Layout => (layout_menu(settings.layout, lang), i18n::LAYOUT_HINT),
            Self::Tabs => (tabs_menu(settings.tabs, lang), i18n::TABS_HINT),
        }
    }
}

struct SettingsWindow {
    focus: FocusHandle,
    page: Page,
    language_open: bool,
}

fn choices(row: Row, menu: Menu, colors: &Palette) -> impl IntoElement {
    let mut choices = div()
        .id(("setting", row as usize))
        .role(Role::RadioGroup)
        .aria_label(menu.name)
        .flex()
        .flex_none()
        .gap_1()
        .p_1()
        .rounded_lg()
        .border_1()
        .border_color(colors.border)
        .bg(colors.panel);

    for (i, item) in menu.items.into_iter().enumerate() {
        let MenuItem::Action {
            name,
            action,
            checked,
            ..
        } = item
        else {
            continue;
        };
        choices = choices.child(
            button(("choice", i), colors, name.clone())
                .role(Role::RadioButton)
                .aria_toggled(if checked {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .px_3()
                .py_1()
                .when(checked, |b| {
                    b.bg(colors.selection)
                        .text_color(colors.selected_text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(name)
                .on_click(move |_, window, cx| {
                    if !checked {
                        window.dispatch_action(action.boxed_clone(), cx);
                    }
                }),
        );
    }
    choices
}

fn selected_name(menu: &Menu) -> SharedString {
    menu.items
        .iter()
        .find_map(|item| match item {
            MenuItem::Action {
                name,
                checked: true,
                ..
            } => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_else(|| menu.name.clone())
}

fn language_option(
    index: usize,
    name: SharedString,
    checked: bool,
    colors: &Palette,
) -> gpui::Stateful<gpui::Div> {
    button(("language", index), colors, name.clone())
        .role(Role::ListBoxOption)
        .aria_selected(checked)
        .justify_between()
        .px_2()
        .py_1()
        .child(name)
        .when(checked, |b| {
            b.bg(colors.selection)
                .text_color(colors.selected_text)
                .child("✓")
        })
}

impl SettingsWindow {
    fn language_select(
        &self,
        menu: Menu,
        colors: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let current = selected_name(&menu);
        let trigger = button(
            "language-select",
            colors,
            format!("{}: {current}", menu.name),
        )
        .aria_expanded(self.language_open)
        .w_full()
        .justify_between()
        .px_3()
        .py_2()
        .border_1()
        .border_color(colors.border)
        .bg(colors.panel)
        .child(current)
        .child("▾")
        .when(!self.language_open, |b| {
            b.on_click(cx.listener(|this, _, _, cx| {
                this.language_open = true;
                cx.notify();
            }))
        });
        let anchor = div().relative().flex_none().w(px(168.)).child(trigger);
        if !self.language_open {
            return anchor;
        }
        let mut popup = filter_popup("language-options", colors)
            .role(Role::ListBox)
            .aria_label(menu.name)
            .w(px(168.))
            .flex()
            .flex_col()
            .gap_1()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.language_open = false;
                cx.notify();
            }));
        for (i, item) in menu.items.into_iter().enumerate() {
            let MenuItem::Action {
                name,
                action,
                checked,
                ..
            } = item
            else {
                continue;
            };
            popup = popup.child(
                language_option(i, name, checked, colors).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.language_open = false;
                        window.focus(&this.focus, cx);
                        cx.notify();
                        if !checked {
                            window.dispatch_action(action.boxed_clone(), cx);
                        }
                    },
                )),
            );
        }
        anchor.child(
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(6.))
                    .offset(point(px(0.), px(40.)))
                    .child(popup),
            )
            .priority(1),
        )
    }

    fn row(
        &self,
        row: Row,
        settings: Settings,
        colors: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let (menu, hint) = row.menu(settings);
        let title = menu.name.clone();
        let control = match row {
            Row::Language => self.language_select(menu, colors, cx).into_any_element(),
            _ => choices(row, menu, colors).into_any_element(),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .py_5()
            .border_t_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap_1()
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .text_sm()
                            .text_color(colors.muted)
                            .child(settings.language.get(hint)),
                    ),
            )
            .child(control)
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = *cx.global::<Settings>();
        let lang = settings.language;
        let colors = Palette::new(settings.theme);
        let title = lang.get(i18n::SETTINGS);
        if window.window_title() != title {
            window.set_window_title(title);
        }

        let mut nav = div()
            .id("settings-sections")
            .role(Role::TabList)
            .aria_label(title)
            .flex()
            .flex_col()
            .flex_none()
            .w(px(206.))
            .gap_1()
            .px_2()
            .py_4()
            .bg(colors.panel)
            .border_r_1()
            .border_color(colors.border);
        for page in [Page::Appearance, Page::Workspace] {
            let label = lang.get(page.title());
            let selected = page == self.page;
            nav = nav.child(
                button(("section", page as usize), &colors, label)
                    .role(Role::Tab)
                    .aria_selected(selected)
                    .justify_start()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .when(selected, |b| {
                        b.bg(colors.selection)
                            .text_color(colors.selected_text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(
                        svg()
                            .data(page.icon())
                            .size(px(18.))
                            .flex_none()
                            .text_color(if selected {
                                colors.selected_text
                            } else {
                                colors.muted
                            }),
                    )
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = page;
                        this.language_open = false;
                        cx.notify();
                    })),
            );
        }
        window_root(&self.focus, lang)
            .key_context("SettingsWindow")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" if this.language_open => {
                        this.language_open = false;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }
                    "escape" => window.remove_window(),
                    "down" if this.language_open => window.focus_next(cx),
                    "up" if this.language_open => window.focus_prev(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .size_full()
            .flex()
            .bg(colors.background)
            .text_sm()
            .text_color(colors.text)
            .child(nav)
            .child(
                div()
                    .id(("settings-page", self.page as usize))
                    .role(Role::TabPanel)
                    .aria_label(lang.get(self.page.title()))
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .p_6()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .pb_4()
                            .child(lang.get(self.page.title())),
                    )
                    .children(
                        self.page
                            .rows()
                            .into_iter()
                            .map(|row| self.row(row, settings, &colors, cx)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn settings_rows_build_with_selected_and_unselected_choices() {
        let settings = Settings::default();
        let colors = Palette::new(settings.theme);
        for page in [Page::Appearance, Page::Workspace] {
            for row in page.rows() {
                let (menu, _) = row.menu(settings);
                if row == Row::Language {
                    for (i, item) in menu.items.into_iter().enumerate() {
                        if let MenuItem::Action { name, checked, .. } = item {
                            let _ = language_option(i, name, checked, &colors);
                        }
                    }
                } else {
                    let _ = choices(row, menu, &colors);
                }
            }
        }
    }

    #[test]
    fn settings_cover_each_view_menu_with_one_selected_choice() {
        for language in [Language::En, Language::Ru] {
            let settings = Settings {
                language,
                ..Default::default()
            };
            let menus = [Page::Appearance, Page::Workspace]
                .into_iter()
                .flat_map(Page::rows)
                .map(|row| row.menu(settings));
            let mut names = Vec::new();
            for (menu, _) in menus {
                if menu.name == language.get(i18n::LANGUAGE) {
                    assert_eq!(
                        selected_name(&menu),
                        match language {
                            Language::En => "English",
                            Language::Ru => "Русский",
                        }
                    );
                }
                assert_eq!(
                    menu.items.iter().filter(|item| item.is_checked()).count(),
                    1
                );
                names.push(menu.name);
            }
            assert_eq!(
                names,
                [i18n::THEME, i18n::LANGUAGE, i18n::LAYOUT, i18n::TABS]
                    .map(|text| language.get(text))
            );
        }
    }
}
