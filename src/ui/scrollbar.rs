use gpui::{
    Along, Axis, Bounds, Context, Div, DragMoveEvent, Empty, EntityId, KeyDownEvent, MouseButton,
    MouseDownEvent, Orientation, Pixels, Role, ScrollHandle, Stateful, canvas, div, fill,
    prelude::*, px,
};

use super::Palette;

pub(super) const THICKNESS: Pixels = px(14.);

struct Thumb {
    start: Pixels,
    length: Pixels,
    travel: Pixels,
    range: Pixels,
}

impl Thumb {
    fn new(viewport: Pixels, range: Pixels, offset: Pixels) -> Option<Self> {
        if range <= px(0.) || viewport <= px(0.) {
            return None;
        }
        let length = (viewport * (viewport / (viewport + range))).max(px(24.).min(viewport / 2.));
        let travel = viewport - length;
        let start = travel * (-offset / range).clamp(0., 1.);
        Some(Self {
            start,
            length,
            travel,
            range,
        })
    }

    fn for_scroll(scroll: &ScrollHandle, axis: Axis) -> Option<Self> {
        Self::new(
            scroll.bounds().size.along(axis),
            scroll.max_offset().along(axis),
            scroll.offset().along(axis),
        )
    }

    fn offset(&self, start: Pixels) -> Pixels {
        -self.range * (start / self.travel).clamp(0., 1.)
    }

    fn move_to(&self, scroll: &ScrollHandle, axis: Axis, start: Pixels) {
        scroll.set_offset(scroll.offset().apply_along(axis, |_| self.offset(start)));
    }
}

#[derive(Clone)]
struct ScrollDrag(EntityId, Axis);

pub(super) fn scrollbar<V: 'static>(
    scroll: &ScrollHandle,
    axis: Axis,
    label: &'static str,
    colors: &Palette,
    grab: fn(&mut V) -> &mut Pixels,
    cx: &Context<V>,
) -> Stateful<Div> {
    let track = colors.border;
    let thumb = colors.muted;
    let paint = scroll.clone();
    let click = scroll.clone();
    let drag = scroll.clone();
    let keys = scroll.clone();
    let bar = div()
        .id(("scrollbar", axis as usize))
        .role(Role::ScrollBar)
        .aria_label(label)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(scroll.max_offset().along(axis).into())
        .aria_numeric_value((-scroll.offset().along(axis)).into())
        .tab_index(0)
        .flex_none()
        .focus_visible(|style| style.bg(colors.selection))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    if let Some(bar) = Thumb::for_scroll(&paint, axis) {
                        let origin = bounds.origin.apply_along(axis.invert(), |p| p + px(3.));
                        let size = bounds.size.apply_along(axis.invert(), |_| px(8.));
                        let thumb_bounds = Bounds::new(
                            origin.apply_along(axis, |p| p + bar.start),
                            size.apply_along(axis, |_| bar.length),
                        );
                        window.paint_quad(
                            fill(Bounds::new(origin, size), track).corner_radii(px(4.)),
                        );
                        window.paint_quad(fill(thumb_bounds, thumb).corner_radii(px(4.)));
                    }
                },
            )
            .size_full(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                let Some(bar) = Thumb::for_scroll(&click, axis) else {
                    return;
                };
                let pos = (event.position - click.bounds().origin).along(axis);
                let grab = grab(view);
                *grab = pos - bar.start;
                if *grab < px(0.) || *grab > bar.length {
                    *grab = bar.length / 2.;
                    bar.move_to(&click, axis, pos - *grab);
                    cx.notify();
                }
            }),
        )
        .on_drag(ScrollDrag(cx.entity_id(), axis), |_, _, _, cx| {
            cx.new(|_| Empty)
        })
        .on_drag_move(
            cx.listener(move |view, event: &DragMoveEvent<ScrollDrag>, _, cx| {
                let source = event.drag(cx);
                if source.0 != cx.entity_id() || source.1 != axis {
                    return;
                }
                let Some(bar) = Thumb::for_scroll(&drag, axis) else {
                    return;
                };
                let pos = (event.event.position - drag.bounds().origin).along(axis) - *grab(view);
                bar.move_to(&drag, axis, pos);
                cx.notify();
            }),
        )
        .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
            let min = -keys.max_offset().along(axis);
            let current = keys.offset().along(axis);
            let next = match (axis, event.keystroke.key.as_str()) {
                (Axis::Horizontal, "left") | (Axis::Vertical, "up") => current + px(48.),
                (Axis::Horizontal, "right") | (Axis::Vertical, "down") => current - px(48.),
                (_, "home") => px(0.),
                (_, "end") => min,
                _ => return,
            };
            keys.set_offset(keys.offset().apply_along(axis, |_| next.clamp(min, px(0.))));
            cx.notify();
        }));
    match axis {
        Axis::Horizontal => bar.aria_orientation(Orientation::Horizontal).h(THICKNESS),
        Axis::Vertical => bar.aria_orientation(Orientation::Vertical).w(THICKNESS),
    }
}

#[test]
fn scrollbar_moves_only_its_axis_and_resizes_when_rows_are_appended() {
    let scroll = ScrollHandle::new();
    let first = Thumb::new(px(200.), px(200.), px(0.)).unwrap();
    first.move_to(&scroll, Axis::Horizontal, first.travel / 2.);
    first.move_to(&scroll, Axis::Vertical, first.travel);
    assert_eq!(scroll.offset(), gpui::point(px(-100.), px(-200.)));

    let next = Thumb::new(px(200.), px(600.), scroll.offset().y).unwrap();
    assert!(next.length < first.length);
    assert!(next.start < next.travel);
    next.move_to(&scroll, Axis::Vertical, next.travel);
    assert_eq!(scroll.offset(), gpui::point(px(-100.), px(-600.)));
}

#[test]
fn scrollbar_maps_both_edges_and_clamps_drags() {
    assert!(Thumb::new(px(320.), px(0.), px(0.)).is_none());
    assert!(Thumb::new(px(0.), px(100.), px(0.)).is_none());
    for range in [px(10.), px(640.), px(100_000.)] {
        let thumb = Thumb::new(px(320.), range, -range / 2.).unwrap();
        assert_eq!(thumb.offset(thumb.start), -range / 2.);
        assert_eq!(thumb.offset(px(-100.)), px(0.));
        assert_eq!(thumb.offset(px(400.)), -range);
    }
}
