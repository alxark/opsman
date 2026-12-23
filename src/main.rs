use gpui::{
    Bounds, Context, DragMoveEvent, Empty, FocusHandle, FontWeight, KeyBinding, KeyDownEvent, Menu,
    MenuItem, MouseButton, MouseDownEvent, Orientation, Pixels, PromptLevel, QuitMode, Role,
    TaskExt, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

actions!(opsman, [Quit, CloseWindow, ShowHelp]);

struct Service {
    name: &'static str,
    badge: &'static str,
    color: u32,
    empty: &'static str,
    hint: &'static str,
}

static SERVICES: [Service; 3] = [
    Service {
        name: "Kubernetes",
        badge: "K8s",
        color: 0x326ce5,
        empty: "No clusters connected",
        hint: "Pods, deployments and services will appear here.",
    },
    Service {
        name: "Amazon Web Services",
        badge: "AWS",
        color: 0x27384d,
        empty: "No AWS accounts connected",
        hint: "Your cloud resources will appear here.",
    },
    Service {
        name: "Docker",
        badge: "D",
        color: 0x0876c9,
        empty: "No Docker hosts connected",
        hint: "Containers, images and volumes will appear here.",
    },
];

const MIN_SIDEBAR: Pixels = px(200.0);
const MIN_WORKSPACE: Pixels = px(360.0);

struct ResizeSidebar;

fn max_sidebar_width(viewport: Pixels) -> Pixels {
    (viewport - MIN_WORKSPACE).max(MIN_SIDEBAR)
}

fn sidebar_width(requested: Pixels, viewport: Pixels) -> Pixels {
    requested.clamp(MIN_SIDEBAR, max_sidebar_width(viewport))
}

struct Opsman {
    focus: FocusHandle,
    selected: &'static Service,
    sidebar_width: Pixels,
    grab_offset: Pixels,
}

impl Opsman {
    fn divider(width: Pixels, viewport: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-divider")
            .role(Role::Splitter)
            .aria_label("Connections panel width")
            .aria_orientation(Orientation::Vertical)
            .aria_numeric_value(width.into())
            .aria_min_numeric_value(MIN_SIDEBAR.into())
            .aria_max_numeric_value(max_sidebar_width(viewport).into())
            .tab_index(0)
            .absolute()
            .top_0()
            .left(width - px(5.0))
            .w(px(10.0))
            .h_full()
            .cursor_col_resize()
            .hover(|style| style.bg(gpui::rgba(0x326ce53d)))
            .focus_visible(|style| style.bg(gpui::rgba(0x326ce580)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.grab_offset = event.position.x - width;
                }),
            )
            .on_drag(ResizeSidebar, |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ResizeSidebar>, window, cx| {
                    this.sidebar_width = sidebar_width(
                        event.event.position.x - this.grab_offset,
                        window.viewport_size().width,
                    );
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let delta = match event.keystroke.key.as_str() {
                    "left" => -16.0,
                    "right" => 16.0,
                    _ => return,
                };
                this.sidebar_width = sidebar_width(width + px(delta), viewport);
                cx.notify();
            }))
    }
}

impl Render for Opsman {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size().width;
        let width = sidebar_width(self.sidebar_width, viewport);
        let header = || {
            div()
                .h(px(56.0))
                .px_5()
                .flex()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(rgb(0xe1e5ec))
                .font_weight(FontWeight::SEMIBOLD)
        };

        let services = SERVICES.iter().map(|service| {
            let selected = self.selected.name == service.name;
            div()
                .id(service.name)
                .role(Role::Tab)
                .aria_label(service.name)
                .aria_selected(selected)
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_3()
                .p_2()
                .rounded_lg()
                .border_1()
                .border_color(gpui::transparent_black())
                .focus_visible(|style| style.border_color(rgb(0x326ce5)))
                .when(selected, |row| {
                    row.bg(rgb(0xe1ebff))
                        .text_color(rgb(0x1847a2))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!selected, |row| row.hover(|style| style.bg(rgb(0xeceff4))))
                .child(
                    div()
                        .size(px(32.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(rgb(service.color))
                        .text_color(rgb(0xffffff))
                        .child(service.badge),
                )
                .child(div().min_w_0().child(service.name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = service;
                    cx.notify();
                }))
        });

        let sidebar = div()
            .w(width)
            .flex_none()
            .bg(rgb(0xf6f8fb))
            .border_r_1()
            .border_color(rgb(0xe1e5ec))
            .child(header().child("Connections"))
            .child(
                div()
                    .id("services")
                    .role(Role::TabList)
                    .aria_label("Connections")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .children(services),
            );

        let workspace = div()
            .id("workspace")
            .role(Role::TabPanel)
            .aria_label(self.selected.name)
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                header()
                    .child(div().text_color(rgb(0x64748b)).child("Workspace"))
                    .child(div().text_color(rgb(0x94a3b8)).child("/"))
                    .child(self.selected.name),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .p_5()
                    .text_center()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.selected.empty),
                    )
                    .child(div().text_color(rgb(0x64748b)).child(self.selected.hint)),
            );

        div()
            .track_focus(&self.focus)
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(|_: &ShowHelp, window, cx| {
                let _answer = window.prompt(
                    PromptLevel::Info,
                    "Opsman Help",
                    Some(
                        "Select a service in Connections to view its workspace.\n\n\
                         Drag the divider to resize the panels, or press Tab to focus it \
                         and use the left and right arrow keys.",
                    ),
                    &["OK"],
                    cx,
                );
            })
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
            })
            .size_full()
            .relative()
            .flex()
            .bg(rgb(0xffffff))
            .text_sm()
            .text_color(rgb(0x1b293b))
            .child(sidebar)
            .child(workspace)
            .child(Self::divider(width, viewport, cx))
    }
}

fn main() {
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
            ]);
            cx.set_menus([
                Menu::new("Opsman").items([MenuItem::action("Quit Opsman", Quit)]),
                Menu::new("File").items([MenuItem::action("Close Window", CloseWindow)]),
                Menu::new("Help").items([MenuItem::action("Opsman Help", ShowHelp)]),
            ]);

            let bounds = Bounds::centered(None, size(px(1040.0), px(680.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(640.0), px(360.0))),
                    ..Default::default()
                },
                |window, cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus, cx);
                    cx.new(|_| Opsman {
                        focus,
                        selected: &SERVICES[0],
                        sidebar_width: px(256.0),
                        grab_offset: px(0.0),
                    })
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[test]
fn sidebar_respects_both_panel_minimums_when_dragging_or_resizing() {
    assert_eq!(sidebar_width(px(-10.0), px(1040.0)), px(200.0));
    assert_eq!(sidebar_width(px(400.0), px(1040.0)), px(400.0));
    assert_eq!(sidebar_width(px(400.0), px(640.0)), px(280.0));
}

#[test]
fn service_names_are_unique_tab_ids() {
    let mut ids = std::collections::HashSet::new();
    for service in &SERVICES {
        assert!(ids.insert(service.name), "duplicate tab: {}", service.name);
    }
}
