use gpui::{
    Bounds, Context, DragMoveEvent, Empty, KeyDownEvent, MouseButton, MouseDownEvent, Orientation,
    Pixels, Role, ScrollHandle, Window, canvas, div, fill, point, prelude::*, px, rems, size,
};

use super::{Buffer, LogView, Palette, Settings, i18n};

impl Buffer {
    pub(super) fn content_width(&mut self, window: &Window) -> Pixels {
        let mut style = window.text_style();
        style.font_family = super::LOG_FONT.into();
        let size = rems(super::LOG_SIZE).to_pixels(window.rem_size());
        let fonts = window.text_system();
        let advance = fonts.layout_width(fonts.resolve_font(&style.font()), size, '0');
        let mut widest = px(0.);
        for (index, width) in &mut self.visible {
            let width = width.get_or_insert_with(|| {
                let text = &self.lines[*index - self.first];
                if text.is_ascii() && !text.contains('\t') {
                    advance * text.len() as f32
                } else {
                    fonts
                        .shape_line(text.clone(), size, &[style.to_run(text.len())], None)
                        .width
                }
            });
            widest = widest.max(*width);
        }
        widest.ceil()
    }
}

struct Thumb {
    left: Pixels,
    width: Pixels,
    travel: Pixels,
    range: Pixels,
}

impl Thumb {
    fn new(viewport: Pixels, range: Pixels, offset: Pixels) -> Option<Self> {
        if range <= px(0.) || viewport <= px(0.) {
            return None;
        }
        let width = (viewport * (viewport / (viewport + range))).max(px(24.).min(viewport / 2.));
        let travel = viewport - width;
        let left = travel * (-offset / range).clamp(0., 1.);
        Some(Self {
            left,
            width,
            travel,
            range,
        })
    }

    fn for_scroll(scroll: &ScrollHandle) -> Option<Self> {
        Self::new(
            scroll.bounds().size.width,
            scroll.max_offset().x,
            scroll.offset().x,
        )
    }

    fn offset(&self, left: Pixels) -> Pixels {
        -self.range * (left / self.travel).clamp(0., 1.)
    }
}

#[derive(Clone)]
struct LogScrollDrag(gpui::EntityId);

impl LogView {
    pub(super) fn scrollbar(&self, colors: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let scroll = self.horizontal.clone();
        let track = colors.border;
        let thumb = colors.muted;
        let lang = cx.global::<Settings>().language;
        div()
            .id("log-scrollbar")
            .role(Role::ScrollBar)
            .aria_label(lang.get(i18n::LOG_SCROLL))
            .aria_orientation(Orientation::Horizontal)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(scroll.max_offset().x.into())
            .aria_numeric_value((-scroll.offset().x).into())
            .tab_index(0)
            .flex_none()
            .mx_2()
            .h(px(14.))
            .focus_visible(|style| style.bg(colors.selection))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        if let Some(bar) = Thumb::for_scroll(&scroll) {
                            let origin = bounds.origin + point(px(0.), px(3.));
                            let track_bounds = Bounds::new(origin, size(bounds.size.width, px(8.)));
                            let thumb_bounds = Bounds::new(
                                origin + point(bar.left, px(0.)),
                                size(bar.width, px(8.)),
                            );
                            window.paint_quad(fill(track_bounds, track).corner_radii(px(4.)));
                            window.paint_quad(fill(thumb_bounds, thumb).corner_radii(px(4.)));
                        }
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    let scroll = &view.horizontal;
                    let Some(bar) = Thumb::for_scroll(scroll) else {
                        return;
                    };
                    let x = event.position.x - scroll.bounds().left();
                    view.grab = x - bar.left;
                    if view.grab < px(0.) || view.grab > bar.width {
                        view.grab = bar.width / 2.;
                        scroll.set_offset(point(bar.offset(x - view.grab), px(0.)));
                        cx.notify();
                    }
                }),
            )
            .on_drag(LogScrollDrag(cx.entity_id()), |_, _, _, cx| {
                cx.new(|_| Empty)
            })
            .on_drag_move(
                cx.listener(|view, event: &DragMoveEvent<LogScrollDrag>, _, cx| {
                    if event.drag(cx).0 != cx.entity_id() {
                        return;
                    }
                    let scroll = &view.horizontal;
                    let Some(bar) = Thumb::for_scroll(scroll) else {
                        return;
                    };
                    let x = event.event.position.x - scroll.bounds().left() - view.grab;
                    scroll.set_offset(point(bar.offset(x), px(0.)));
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                let scroll = &view.horizontal;
                let min = -scroll.max_offset().x;
                let x = match event.keystroke.key.as_str() {
                    "left" => scroll.offset().x + px(48.),
                    "right" => scroll.offset().x - px(48.),
                    "home" => px(0.),
                    "end" => min,
                    _ => return,
                };
                scroll.set_offset(point(x.clamp(min, px(0.)), px(0.)));
                cx.notify();
            }))
    }
}

#[test]
fn scrollbar_maps_both_edges_and_clamps_drags() {
    assert!(Thumb::new(px(320.), px(0.), px(0.)).is_none());
    for range in [px(10.), px(640.), px(100_000.)] {
        let thumb = Thumb::new(px(320.), range, -range / 2.).unwrap();
        assert_eq!(thumb.offset(thumb.left), -range / 2.);
        assert_eq!(thumb.offset(px(-100.)), px(0.));
        assert_eq!(thumb.offset(px(400.)), -range);
    }
}
