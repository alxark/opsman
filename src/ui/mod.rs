mod details;
mod filters;
mod sidebar;
mod status_bar;
mod theme;
mod workspace;

use std::{collections::HashMap, sync::Arc};

use gpui::{
    Bounds, Context, DragMoveEvent, Empty, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, Menu,
    MenuItem, MouseButton, MouseDownEvent, Orientation, Pixels, PromptLevel, QuitMode, Role, Task,
    TaskExt, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, size,
};
use gpui_platform::application;
use tokio::{runtime::Handle, task::JoinHandle};

use crate::config::{self, Layout, Setting, Settings, Theme};
use crate::core::{Connection, Registry, ResourceKind, ResourceTable, Result, Session};
use crate::i18n::{self, Language, Text};
use status_bar::StatusBar;
use theme::Palette;

actions!(
    opsman,
    [
        Quit,
        CloseWindow,
        ShowHelp,
        LightTheme,
        DarkTheme,
        Russian,
        English,
        VerticalLayout,
        HorizontalLayout
    ]
);

impl gpui::Global for Settings {}

fn theme_menu(theme: Theme, lang: Language) -> Menu {
    Menu::new(lang.get(i18n::THEME)).items([
        MenuItem::action(lang.get(i18n::LIGHT), LightTheme).checked(theme == Theme::Light),
        MenuItem::action(lang.get(i18n::DARK), DarkTheme).checked(theme == Theme::Dark),
    ])
}

fn language_menu(lang: Language) -> Menu {
    Menu::new(lang.get(i18n::LANGUAGE)).items([
        MenuItem::action("Русский", Russian).checked(lang == Language::Ru),
        MenuItem::action("English", English).checked(lang == Language::En),
    ])
}

fn layout_menu(layout: Layout, lang: Language) -> Menu {
    Menu::new(lang.get(i18n::LAYOUT)).items([
        MenuItem::action(lang.get(i18n::VERTICAL), VerticalLayout)
            .checked(layout == Layout::Vertical),
        MenuItem::action(lang.get(i18n::HORIZONTAL), HorizontalLayout)
            .checked(layout == Layout::Horizontal),
    ])
}

fn apply_settings(settings: Settings, cx: &mut gpui::App) -> Palette {
    let lang = settings.language;
    let colors = Palette::new(settings.theme);
    cx.set_global(settings);
    cx.set_window_appearance(Some(colors.appearance));
    cx.set_menus([
        Menu::new("Opsman").items([MenuItem::action(lang.get(i18n::QUIT), Quit)]),
        Menu::new(lang.get(i18n::FILE))
            .items([MenuItem::action(lang.get(i18n::CLOSE), CloseWindow)]),
        Menu::new(lang.get(i18n::VIEW)).items([
            MenuItem::submenu(theme_menu(settings.theme, lang)),
            MenuItem::submenu(language_menu(lang)),
            MenuItem::submenu(layout_menu(settings.layout, lang)),
        ]),
        Menu::new(lang.get(i18n::HELP))
            .items([MenuItem::action(lang.get(i18n::HELP_TITLE), ShowHelp)]),
    ]);
    colors
}

enum Status {
    Disconnected,
    Connecting,
    Connected(Arc<dyn Session>),
    Failed(Text),
}

struct Branch {
    connection: Connection,
    expanded: bool,
    status: Status,
}

struct Selection {
    index: usize,
    kind: ResourceKind,
    table: Option<Result<ResourceTable>>,
    row: Option<usize>,
    filters: filters::Filters,
    _task: Task<()>,
}

fn header(colors: &Palette) -> gpui::Div {
    div()
        .h(px(56.0))
        .flex_none()
        .px_5()
        .flex()
        .items_center()
        .gap_3()
        .border_b_1()
        .border_color(colors.border)
        .font_weight(FontWeight::SEMIBOLD)
}

const MIN_SIDEBAR: Pixels = px(200.0);
const MIN_WORKSPACE: Pixels = px(360.0);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Column {
    provider: &'static str,
    resource: &'static str,
    index: usize,
}

#[derive(Clone, Copy)]
enum Resize {
    Sidebar,
    Column(Column),
}

fn max_sidebar_width(viewport: Pixels) -> Pixels {
    (viewport - MIN_WORKSPACE).max(MIN_SIDEBAR)
}

fn sidebar_width(requested: Pixels, viewport: Pixels) -> Pixels {
    requested.clamp(MIN_SIDEBAR, max_sidebar_width(viewport))
}

struct Opsman {
    focus: FocusHandle,
    colors: Palette,
    status_bar: StatusBar,
    runtime: Handle,
    branches: Vec<Branch>,
    messages: Vec<Text>,
    selected: Option<Selection>,
    sidebar_width: Pixels,
    column_widths: HashMap<Column, Pixels>,
    grab_offset: Pixels,
}

impl Opsman {
    fn new(
        focus: FocusHandle,
        colors: Palette,
        runtime: Handle,
        discovery: JoinHandle<Registry>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            let registry = discovery.await;
            let _ = this.update(cx, |this, cx| {
                match registry {
                    Ok(registry) => {
                        this.messages = registry.errors;
                        this.branches = registry
                            .connections
                            .into_iter()
                            .map(|connection| Branch {
                                connection,
                                expanded: false,
                                status: Status::Disconnected,
                            })
                            .collect();
                        if this.branches.is_empty() && this.messages.is_empty() {
                            this.messages.push(i18n::NO_CONNECTIONS);
                        }
                    }
                    Err(_) => this.messages = vec![i18n::DISCOVERY_FAILED],
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            focus,
            colors,
            status_bar: StatusBar::new(cx),
            runtime,
            branches: Vec::new(),
            messages: vec![i18n::LOADING],
            selected: None,
            sidebar_width: px(280.0),
            column_widths: HashMap::new(),
            grab_offset: px(0.0),
        }
    }

    fn change_setting(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        let mut settings = *cx.global::<Settings>();
        setting.apply(&mut settings);
        self.colors = apply_settings(settings, cx);
        cx.refresh_windows();
        if let Err(error) = setting.save() {
            let lang = settings.language;
            let _answer = window.prompt(
                PromptLevel::Warning,
                lang.get(i18n::UNSAVED),
                Some(&format!(
                    "~/.config/opsman/config.yaml: {}",
                    lang.get(config::error_message(&error))
                )),
                &["OK"],
                cx,
            );
        }
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let branch = &mut self.branches[index];
        branch.expanded = !branch.expanded;
        cx.notify();
        if !branch.expanded || matches!(branch.status, Status::Connected(_) | Status::Connecting) {
            return;
        }
        branch.status = Status::Connecting;
        let provider = branch.connection.provider.clone();
        let name = branch.connection.name.clone();
        let request = self
            .runtime
            .spawn(async move { provider.connect(&name).await });
        cx.spawn(async move |this, cx| {
            let result = request.await.unwrap_or(Err(i18n::CONNECT_FAILED));
            let _ = this.update(cx, |this, cx| {
                this.branches[index].status = match result {
                    Ok(session) => Status::Connected(session),
                    Err(error) => Status::Failed(error),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn select(&mut self, index: usize, kind: ResourceKind, cx: &mut Context<Self>) {
        let Status::Connected(session) = &self.branches[index].status else {
            return;
        };
        let session = session.clone();
        let request = self.runtime.spawn(async move { session.list(kind).await });
        // Replacing the selection drops its GPUI task so late responses cannot overwrite it.
        let task = cx.spawn(async move |this, cx| {
            let table = request.await.unwrap_or(Err(i18n::LIST_FAILED));
            let _ = this.update(cx, |this, cx| {
                if let Some(selected) = &mut this.selected {
                    if let Ok(table) = &table {
                        selected.filters = filters::Filters::new(table, cx);
                    }
                    selected.table = Some(table);
                    cx.notify();
                }
            });
        });
        self.selected = Some(Selection {
            index,
            kind,
            table: None,
            row: None,
            filters: filters::Filters::default(),
            _task: task,
        });
        cx.notify();
    }

    fn resize(&mut self, target: Resize, width: Pixels, viewport: Pixels, cx: &mut Context<Self>) {
        match target {
            Resize::Sidebar => self.sidebar_width = sidebar_width(width, viewport),
            Resize::Column(column) => {
                self.column_widths.insert(column, width);
            }
        }
        cx.notify();
    }

    fn divider(
        &self,
        target: Resize,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = match target {
            Resize::Sidebar => gpui::ElementId::from("sidebar-divider"),
            Resize::Column(column) => ("column-divider", column.index).into(),
        };
        div()
            .id(id)
            .role(Role::Splitter)
            .aria_orientation(Orientation::Vertical)
            .aria_numeric_value(width.into())
            .tab_index(0)
            .absolute()
            .top_0()
            .w(px(10.0))
            .h_full()
            .cursor_col_resize()
            .hover(|style| style.bg(self.colors.accent.opacity(0.24)))
            .focus_visible(|style| style.bg(self.colors.accent.opacity(0.50)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.grab_offset = event.position.x - width;
                }),
            )
            .on_drag(target, |_, _, _, cx| cx.new(|_| Empty))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let delta = match event.keystroke.key.as_str() {
                    "left" => -16.0,
                    "right" => 16.0,
                    _ => return,
                };
                this.resize(target, width + px(delta), window.viewport_size().width, cx);
            }))
    }
}

impl Render for Opsman {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size().width;
        let width = sidebar_width(self.sidebar_width, viewport);
        let lang = cx.global::<Settings>().language;

        div()
            .track_focus(&self.focus)
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<Resize>, window, cx| {
                    let width = event.event.position.x - this.grab_offset;
                    this.resize(*event.drag(cx), width, window.viewport_size().width, cx);
                }),
            )
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(cx.listener(|this, _: &LightTheme, window, cx| {
                this.change_setting(Setting::Theme(Theme::Light), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DarkTheme, window, cx| {
                this.change_setting(Setting::Theme(Theme::Dark), window, cx)
            }))
            .on_action(cx.listener(|this, _: &Russian, window, cx| {
                this.change_setting(Setting::Language(Language::Ru), window, cx)
            }))
            .on_action(cx.listener(|this, _: &English, window, cx| {
                this.change_setting(Setting::Language(Language::En), window, cx)
            }))
            .on_action(cx.listener(|this, _: &VerticalLayout, window, cx| {
                this.change_setting(Setting::Layout(Layout::Vertical), window, cx)
            }))
            .on_action(cx.listener(|this, _: &HorizontalLayout, window, cx| {
                this.change_setting(Setting::Layout(Layout::Horizontal), window, cx)
            }))
            .on_action(move |_: &ShowHelp, window, cx| {
                let _answer = window.prompt(
                    PromptLevel::Info,
                    lang.get(i18n::HELP_TITLE),
                    Some(lang.get(i18n::HELP_BODY)),
                    &["OK"],
                    cx,
                );
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if this.selected.as_mut().is_some_and(|s| s.filters.dismiss()) {
                        window.focus(&this.focus, cx);
                        cx.notify();
                    } else {
                        this.close_details(window, cx);
                    }
                } else if event.keystroke.key == "tab" {
                    window.prevent_default();
                    cx.stop_propagation();
                    if event.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(self.colors.background)
            .text_sm()
            .text_color(self.colors.text)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(width, lang, cx))
                    .child(self.workspace(lang, viewport - width, cx))
                    .child(
                        self.divider(Resize::Sidebar, width, cx)
                            .aria_label(lang.get(i18n::PANEL_WIDTH))
                            .aria_min_numeric_value(MIN_SIDEBAR.into())
                            .aria_max_numeric_value(max_sidebar_width(viewport).into())
                            .left(width - px(5.0)),
                    ),
            )
            .child(self.status_bar.render(&self.colors, &self.branches, lang))
    }
}

pub fn run(runtime: Handle, discovery: JoinHandle<Registry>, settings: Settings) {
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
            ]);
            let colors = apply_settings(settings, cx);

            let bounds = Bounds::centered(None, size(px(1040.0), px(680.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(640.0), px(360.0))),
                    ..Default::default()
                },
                move |window, cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    cx.new(|cx| Opsman::new(focus, colors, runtime, discovery, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[test]
fn theme_menu_marks_only_the_active_theme() {
    for (theme, checked) in [(Theme::Light, [true, false]), (Theme::Dark, [false, true])] {
        let menu = theme_menu(theme, Language::En);
        assert_eq!(
            menu.items
                .iter()
                .map(MenuItem::is_checked)
                .collect::<Vec<_>>(),
            checked
        );
    }
}

#[test]
fn layout_menu_marks_only_the_selected_orientation() {
    for (layout, checked) in [
        (Layout::Vertical, [true, false]),
        (Layout::Horizontal, [false, true]),
    ] {
        let menu = layout_menu(layout, Language::En);
        assert_eq!(menu.name.as_ref(), "Layout");
        assert_eq!(
            menu.items
                .iter()
                .map(MenuItem::is_checked)
                .collect::<Vec<_>>(),
            checked
        );
    }
}

#[test]
fn language_menu_marks_only_the_selected_language() {
    for (lang, title, checked) in [
        (Language::Ru, "Язык", [true, false]),
        (Language::En, "Language", [false, true]),
    ] {
        let menu = language_menu(lang);
        assert_eq!(menu.name.as_ref(), title);
        assert_eq!(
            menu.items
                .iter()
                .map(MenuItem::is_checked)
                .collect::<Vec<_>>(),
            checked
        );
    }
}

#[test]
fn sidebar_respects_both_panel_minimums_when_dragging_or_resizing() {
    assert_eq!(sidebar_width(px(-10.0), px(1040.0)), px(200.0));
    assert_eq!(sidebar_width(px(400.0), px(1040.0)), px(400.0));
    assert_eq!(sidebar_width(px(400.0), px(640.0)), px(280.0));
}
