mod details;
mod filters;
mod logs;
mod overview;
mod profiles;
mod scrollbar;
mod settings;
mod sidebar;
mod status_bar;
mod tabs;
mod text_view;
mod theme;
mod workspace;
mod yaml;

use std::{collections::HashMap, sync::Arc};

use gpui::{
    Bounds, Context, DragMoveEvent, Empty, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, Menu,
    MenuItem, MouseButton, MouseDownEvent, Orientation, Pixels, PromptLevel, QuitMode, Role,
    TaskExt, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, size,
};
use gpui_platform::application;
use tokio::{runtime::Handle, task::JoinHandle};

use crate::config::{self, Layout, Setting, Settings, Theme};
use crate::core::{Connection, Registry, RequestTracker, ResourceFolder, Session};
use crate::i18n::{self, Language, Text};
use status_bar::StatusBar;
use tabs::Tabs;
use theme::Palette;

actions!(
    opsman,
    [
        Quit,
        CloseWindow,
        CloseTab,
        OpenSettings,
        ShowHelp,
        LightTheme,
        DarkTheme,
        Russian,
        English,
        VerticalLayout,
        HorizontalLayout,
        VerticalTabs,
        HorizontalTabs
    ]
);

impl gpui::Global for Settings {}

const APP_NAME: &str = "OpsMan";

fn file_menu(lang: Language) -> Menu {
    Menu::new(lang.get(i18n::FILE)).items([
        MenuItem::action(lang.get(i18n::SETTINGS), OpenSettings),
        MenuItem::separator(),
        MenuItem::action(lang.get(i18n::CLOSE_TAB), CloseTab),
        MenuItem::action(lang.get(i18n::CLOSE), CloseWindow),
    ])
}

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

fn tabs_menu(tabs: Layout, lang: Language) -> Menu {
    Menu::new(lang.get(i18n::TABS)).items([
        MenuItem::action(lang.get(i18n::VERTICAL), VerticalTabs).checked(tabs == Layout::Vertical),
        MenuItem::action(lang.get(i18n::HORIZONTAL), HorizontalTabs)
            .checked(tabs == Layout::Horizontal),
    ])
}

fn apply_settings(settings: Settings, cx: &mut gpui::App) {
    let lang = settings.language;
    let colors = Palette::new(settings.theme);
    cx.set_global(settings);
    cx.set_window_appearance(Some(colors.appearance));
    cx.set_menus([
        Menu::new(APP_NAME).items([MenuItem::action(lang.get(i18n::QUIT), Quit)]),
        file_menu(lang),
        Menu::new(lang.get(i18n::VIEW)).items([
            MenuItem::submenu(theme_menu(settings.theme, lang)),
            MenuItem::submenu(language_menu(lang)),
            MenuItem::submenu(layout_menu(settings.layout, lang)),
            MenuItem::submenu(tabs_menu(settings.tabs, lang)),
        ]),
        Menu::new(lang.get(i18n::HELP))
            .items([MenuItem::action(lang.get(i18n::HELP_TITLE), ShowHelp)]),
    ]);
}

fn change_setting(setting: Setting, window: &mut Window, cx: &mut gpui::App) {
    let mut settings = *cx.global::<Settings>();
    setting.apply(&mut settings);
    apply_settings(settings, cx);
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

fn window_root(focus: &FocusHandle, lang: Language) -> gpui::Div {
    div()
        .track_focus(focus)
        .on_action(|_: &CloseWindow, window, _| window.remove_window())
        .on_action(|_: &LightTheme, w, cx| change_setting(Setting::Theme(Theme::Light), w, cx))
        .on_action(|_: &DarkTheme, w, cx| change_setting(Setting::Theme(Theme::Dark), w, cx))
        .on_action(|_: &Russian, w, cx| change_setting(Setting::Language(Language::Ru), w, cx))
        .on_action(|_: &English, w, cx| change_setting(Setting::Language(Language::En), w, cx))
        .on_action(|_: &VerticalLayout, w, cx| {
            change_setting(Setting::Layout(Layout::Vertical), w, cx)
        })
        .on_action(|_: &HorizontalLayout, w, cx| {
            change_setting(Setting::Layout(Layout::Horizontal), w, cx)
        })
        .on_action(|_: &VerticalTabs, w, cx| change_setting(Setting::Tabs(Layout::Vertical), w, cx))
        .on_action(|_: &HorizontalTabs, w, cx| {
            change_setting(Setting::Tabs(Layout::Horizontal), w, cx)
        })
        .on_action(move |_: &ShowHelp, window, cx| {
            let _answer = window.prompt(
                PromptLevel::Info,
                lang.get(i18n::HELP_TITLE),
                Some(lang.get(i18n::HELP_BODY)),
                &["OK"],
                cx,
            );
        })
        .on_key_down(|event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "tab" {
                window.prevent_default();
                cx.stop_propagation();
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
        })
}

struct TextTip(gpui::SharedString);

impl Render for TextTip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::new(cx.global::<Settings>().theme);
        div()
            .max_w((window.viewport_size().width - px(16.)).min(px(480.)))
            .whitespace_normal()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.panel)
            .text_color(colors.text)
            .text_xs()
            .child(self.0.clone())
    }
}

enum Status {
    Disconnected,
    Connecting,
    Connected(Arc<dyn Session>),
    Failed(Text),
}

struct Branch {
    connection: Connection,
    subtype: Option<String>,
    namespaces: Option<Vec<String>>,
    expanded: bool,
    folders: Vec<(&'static ResourceFolder, bool)>,
    status: Status,
}

fn collapsed_folders(
    folders: &'static [ResourceFolder],
) -> impl Iterator<Item = (&'static ResourceFolder, bool)> {
    folders.iter().map(|folder| (folder, false))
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
const MIN_TABS: Pixels = px(164.0);
const MIN_WORKSPACE: Pixels = px(360.0);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Column {
    provider: &'static str,
    resource: &'static str,
    index: usize,
}

#[derive(Clone, Copy)]
enum Resize {
    Sidebar { tabs: Pixels },
    Tabs { sidebar: Pixels },
    Column(Column),
}

fn max_sidebar_width(viewport: Pixels) -> Pixels {
    (viewport - MIN_WORKSPACE).max(MIN_SIDEBAR)
}

fn sidebar_width(requested: Pixels, viewport: Pixels) -> Pixels {
    requested.clamp(MIN_SIDEBAR, max_sidebar_width(viewport))
}

fn max_tabs_width(available: Pixels) -> Pixels {
    (available - MIN_WORKSPACE).max(MIN_TABS)
}

fn vertical_tabs_width(requested: Pixels, viewport: Pixels, layout: Layout, open: bool) -> Pixels {
    if open && layout == Layout::Vertical {
        requested.clamp(MIN_TABS, max_tabs_width(viewport - MIN_SIDEBAR))
    } else {
        px(0.0)
    }
}

struct Opsman {
    focus: FocusHandle,
    colors: Palette,
    status_bar: StatusBar,
    requests: RequestTracker,
    runtime: Handle,
    branches: Vec<Branch>,
    profiles: config::Profiles,
    messages: Vec<Text>,
    tabs: Tabs,
    sidebar_width: Pixels,
    tabs_width: Pixels,
    column_widths: HashMap<Column, Pixels>,
    grab_offset: Pixels,
}

impl Opsman {
    fn new(
        focus: FocusHandle,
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
                        match config::Profiles::load() {
                            Ok(profiles) => this.profiles = profiles,
                            Err(_) => this.messages.push(i18n::PROFILES_ERROR),
                        }
                        this.branches = registry
                            .connections
                            .into_iter()
                            .map(|connection| Branch {
                                connection,
                                subtype: None,
                                namespaces: None,
                                expanded: false,
                                folders: Vec::new(),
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
        let mut orientation = cx.global::<Settings>().tabs;
        cx.observe_global::<Settings>(move |this, cx| {
            let settings = cx.global::<Settings>();
            this.colors = Palette::new(settings.theme);
            if orientation != settings.tabs {
                orientation = settings.tabs;
                this.tabs.reveal_active();
            }
        })
        .detach();
        let requests = RequestTracker::default();
        Self {
            focus,
            colors: Palette::new(cx.global::<Settings>().theme),
            status_bar: StatusBar::new(requests.clone(), cx),
            requests,
            runtime,
            branches: Vec::new(),
            profiles: config::Profiles::default(),
            messages: vec![i18n::LOADING],
            tabs: Tabs::default(),
            sidebar_width: px(280.0),
            tabs_width: px(216.0),
            column_widths: HashMap::new(),
            grab_offset: px(0.0),
        }
    }

    fn set_expanded(&mut self, index: usize, expanded: bool, cx: &mut Context<Self>) {
        let branch = &mut self.branches[index];
        branch.expanded = expanded;
        cx.notify();
        if !branch.expanded || matches!(branch.status, Status::Connected(_) | Status::Connecting) {
            return;
        }
        branch.status = Status::Connecting;
        self.update_overview(index, cx);
        let branch = &self.branches[index];
        let provider = branch.connection.provider.clone();
        let requests = self
            .requests
            .for_connection(provider.id(), &branch.connection.name);
        let request = self
            .runtime
            .spawn(async move { provider.connect(requests).await });
        cx.spawn(async move |this, cx| {
            let result = request.await.unwrap_or(Err(i18n::CONNECT_FAILED));
            let probe = this.update(cx, |this, cx| {
                let branch = &mut this.branches[index];
                let mut probe = None;
                branch.status = match result {
                    Ok(session) => {
                        branch.folders = collapsed_folders(session.folders()).collect();
                        let worker = session.clone();
                        probe = Some(
                            this.runtime
                                .spawn(async move { worker.optional_folders().await }),
                        );
                        Status::Connected(session)
                    }
                    Err(error) => Status::Failed(error),
                };
                this.update_overview(index, cx);
                this.load_active_if_needed(cx);
                cx.notify();
                probe
            });
            if let Ok(Some(probe)) = probe
                && let Ok(folders) = probe.await
                && !folders.is_empty()
            {
                let _ = this.update(cx, |this, cx| {
                    this.branches[index]
                        .folders
                        .extend(collapsed_folders(folders));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn resize(&mut self, target: Resize, width: Pixels, viewport: Pixels, cx: &mut Context<Self>) {
        match target {
            Resize::Sidebar { tabs } => {
                self.sidebar_width = sidebar_width(width, viewport - tabs);
            }
            Resize::Tabs { sidebar } => {
                // Keep the left edge fixed even when the window has squeezed the sidebar.
                self.sidebar_width = sidebar;
                self.tabs_width = width.clamp(MIN_TABS, max_tabs_width(viewport - sidebar));
            }
            Resize::Column(column) => {
                self.column_widths.insert(column, width);
            }
        }
        cx.notify();
    }

    fn splitter(&self, id: gpui::ElementId, layout: Layout) -> gpui::Stateful<gpui::Div> {
        let handle = div()
            .id(id)
            .role(Role::Splitter)
            .tab_index(0)
            .absolute()
            .hover(|style| style.bg(self.colors.accent.opacity(0.24)))
            .focus_visible(|style| style.bg(self.colors.accent.opacity(0.50)));
        match layout {
            Layout::Vertical => handle
                .aria_orientation(Orientation::Vertical)
                .top_0()
                .w(px(10.0))
                .h_full()
                .cursor_col_resize(),
            Layout::Horizontal => handle
                .aria_orientation(Orientation::Horizontal)
                .left_0()
                .h(px(10.0))
                .w_full()
                .cursor_row_resize(),
        }
    }

    fn divider(
        &self,
        target: Resize,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = match target {
            Resize::Sidebar { .. } => gpui::ElementId::from("sidebar-divider"),
            Resize::Tabs { .. } => gpui::ElementId::from("tabs-divider"),
            Resize::Column(column) => ("column-divider", column.index).into(),
        };
        self.splitter(id, Layout::Vertical)
            .aria_numeric_value(width.into())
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
        let settings = *cx.global::<Settings>();
        let lang = settings.language;
        let tabs = vertical_tabs_width(
            self.tabs_width,
            viewport,
            settings.tabs,
            self.tabs.has_tabs(),
        );
        let available = viewport - tabs;
        let width = sidebar_width(self.sidebar_width, available);

        window_root(&self.focus, lang)
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<Resize>, window, cx| {
                    let width = event.event.position.x - this.grab_offset;
                    this.resize(*event.drag(cx), width, window.viewport_size().width, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.close_active_tab(window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if this.tabs.namespace_picker.take().is_some() {
                        this.focus_tab(window, cx);
                        cx.notify();
                    } else if this
                        .tabs
                        .active_mut()
                        .is_some_and(|s| s.filters.dismiss() || s.log_picker.take().is_some())
                    {
                        window.focus(&this.focus, cx);
                        cx.notify();
                    } else {
                        this.close_details(window, cx);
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
                header(&self.colors)
                    .id("toolbar")
                    .role(Role::Toolbar)
                    .aria_label(lang.get(i18n::TOOLBAR))
                    .h(px(46.0))
                    .bg(self.colors.panel),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(width, lang, cx))
                    .children(
                        self.tab_strip(Layout::Vertical, lang, cx)
                            .map(|strip| strip.w(tabs)),
                    )
                    .child(self.workspace(lang, available - width, cx))
                    .child(
                        self.divider(Resize::Sidebar { tabs }, width, cx)
                            .aria_label(lang.get(i18n::PANEL_WIDTH))
                            .aria_min_numeric_value(MIN_SIDEBAR.into())
                            .aria_max_numeric_value(max_sidebar_width(available).into())
                            .left(width - px(5.0)),
                    )
                    .when(tabs > px(0.0), |panels| {
                        panels.child(
                            self.divider(Resize::Tabs { sidebar: width }, tabs, cx)
                                .aria_label(lang.get(i18n::TABS_WIDTH))
                                .aria_min_numeric_value(MIN_TABS.into())
                                .aria_max_numeric_value(max_tabs_width(viewport - width).into())
                                .left(width + tabs - px(5.0)),
                        )
                    }),
            )
            .child(self.status_bar.render(&self.colors, &self.branches, lang))
    }
}

pub fn run(runtime: Handle, discovery: JoinHandle<Registry>, settings: Settings) {
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.on_action(|_: &OpenSettings, cx| cx.defer(settings::open));
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-,", OpenSettings, None),
                KeyBinding::new("cmd-w", CloseTab, None),
                KeyBinding::new("cmd-w", CloseWindow, Some("SettingsWindow")),
                KeyBinding::new("cmd-w", CloseWindow, Some("ProfilesWindow")),
                KeyBinding::new("cmd-shift-w", CloseWindow, None),
            ]);
            apply_settings(settings, cx);

            let bounds = Bounds::centered(None, size(px(1040.0), px(680.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(640.0), px(360.0))),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title(APP_NAME);
                    let main_id = window.window_handle().window_id();
                    cx.on_window_closed(move |cx, id| {
                        if id == main_id {
                            cx.quit();
                        }
                    })
                    .detach();
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    cx.new(|cx| Opsman::new(focus, runtime, discovery, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[test]
fn file_menu_opens_settings_in_both_languages() {
    for (lang, label) in [(Language::Ru, "Настройки"), (Language::En, "Settings")] {
        let menu = file_menu(lang);
        assert_eq!(menu.name.as_ref(), lang.get(i18n::FILE));
        assert!(menu.items.iter().any(|item| matches!(
            item, MenuItem::Action { name, action, .. }
                if name.as_ref() == label && action.as_any().is::<OpenSettings>()
        )));
    }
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
fn tabs_menu_marks_the_active_tab_orientation() {
    for (tabs, checked) in [
        (Layout::Vertical, [true, false]),
        (Layout::Horizontal, [false, true]),
    ] {
        let menu = tabs_menu(tabs, Language::En);
        assert_eq!(menu.name.as_ref(), "Tabs");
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
fn optional_folders_start_collapsed_without_resetting_other_folders() {
    const BASE: ResourceFolder = ResourceFolder {
        id: "workloads",
        label: i18n::WORKLOADS,
        overview: None,
        kinds: &[],
    };
    const EXTRA: ResourceFolder = ResourceFolder {
        id: "helm",
        label: i18n::HELM,
        ..BASE
    };
    let mut first: Vec<_> = collapsed_folders(&[BASE]).collect();
    let second: Vec<_> = collapsed_folders(&[BASE]).collect();
    first[0].1 = true;
    first.extend(collapsed_folders(&[EXTRA]));
    assert!(matches!(first.as_slice(), [(_, true), (_, false)]));
    assert!(matches!(second.as_slice(), [(_, false)]));
}

#[test]
fn sidebar_respects_both_panel_minimums_when_dragging_or_resizing() {
    assert_eq!(sidebar_width(px(-10.0), px(1040.0)), px(200.0));
    assert_eq!(sidebar_width(px(400.0), px(1040.0)), px(400.0));
    assert_eq!(sidebar_width(px(400.0), px(640.0)), px(280.0));
}

#[test]
fn only_open_vertical_tabs_reserve_a_column_between_tree_and_content() {
    assert_eq!(
        vertical_tabs_width(px(216.), px(1040.), Layout::Horizontal, true),
        px(0.)
    );
    assert_eq!(
        vertical_tabs_width(px(216.), px(1040.), Layout::Vertical, false),
        px(0.)
    );
    for (viewport, expected) in [(1040., 360.), (760., 360.), (640., 276.)] {
        let tabs = vertical_tabs_width(px(216.), px(viewport), Layout::Vertical, true);
        let available = px(viewport) - tabs;
        let tree = sidebar_width(px(900.), available);
        assert!(tabs > px(0.));
        assert!(tree >= MIN_SIDEBAR);
        assert_eq!(available - tree, px(expected));
    }
}

#[test]
fn vertical_tabs_respect_user_width_and_leave_space_for_content() {
    let width = |requested, viewport| {
        vertical_tabs_width(px(requested), px(viewport), Layout::Vertical, true)
    };
    assert_eq!(width(100., 1040.), MIN_TABS);
    assert_eq!(width(320., 1040.), px(320.));
    assert_eq!(width(320., 800.), px(240.));
    assert_eq!(width(320., 640.), MIN_TABS);
    assert_eq!(max_tabs_width(px(1040.) - px(280.)), px(400.));
}
