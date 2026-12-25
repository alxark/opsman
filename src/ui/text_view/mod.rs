mod document;

use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, DragMoveEvent, Empty, FocusHandle,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Role, ScrollHandle, ShapedLine, Task,
    TextAlign, Window, canvas, div, fill, point, prelude::*, px, rems, size,
};

use super::{Palette, Settings};
use document::Document;

const HEIGHT: Pixels = px(19.);
const FONT: &str = "Menlo";
const FONT_SIZE: f32 = 0.8;

#[derive(Clone)]
struct TextSelection(gpui::EntityId);

pub(super) struct TextView {
    label: String,
    focus: FocusHandle,
    document: Document,
    scroll: ScrollHandle,
    gutter: Pixels,
    measured: Option<(Pixels, Pixels)>,
    preferred_x: Option<Pixels>,
    caret_visible: bool,
    blink: Option<Task<()>>,
}

impl TextView {
    pub fn new(label: String, text: String, focus: FocusHandle) -> Self {
        Self {
            label,
            focus,
            document: Document::new(text),
            scroll: ScrollHandle::new(),
            gutter: px(0.),
            measured: None,
            preferred_x: None,
            caret_visible: true,
            blink: None,
        }
    }

    fn shape(text: &str, window: &Window, color: gpui::Rgba) -> ShapedLine {
        let mut style = window.text_style();
        style.font_family = FONT.into();
        style.color = color.into();
        window.text_system().shape_line(
            text.to_owned().into(),
            rems(FONT_SIZE).to_pixels(window.rem_size()),
            &[style.to_run(text.len())],
            None,
        )
    }

    fn line(&self, row: usize, window: &Window, color: impl Into<gpui::Rgba>) -> ShapedLine {
        Self::shape(
            &self.document.text[self.document.line(row)],
            window,
            color.into(),
        )
    }

    fn width(&mut self, window: &Window, colors: &Palette) -> Pixels {
        let font_size = rems(FONT_SIZE).to_pixels(window.rem_size());
        if let Some((size, width)) = self.measured
            && size == font_size
        {
            return width;
        }
        let fonts = window.text_system();
        let advance = fonts.layout_width(fonts.resolve_font(&gpui::font(FONT)), font_size, '0');
        self.gutter = advance * self.document.rows().to_string().len() as f32 + px(26.);
        let mut widest = px(0.);
        for text in self.document.text.split('\n') {
            let width = if text.is_ascii() && !text.contains('\t') {
                advance * text.len() as f32
            } else {
                Self::shape(text, window, colors.text).width
            };
            widest = widest.max(width);
        }
        let width = (self.gutter + widest + px(12.)).ceil();
        self.measured = Some((font_size, width));
        width
    }

    fn index_at(&self, position: Point<Pixels>, window: &Window) -> usize {
        let viewport = position - self.scroll.bounds().origin;
        let local = viewport - self.scroll.offset();
        let row = ((local.y / HEIGHT).floor() as usize).min(self.document.rows() - 1);
        if viewport.x < self.gutter {
            return self.document.line(row).start;
        }
        let line = self.line(row, window, gpui::black());
        self.document.line(row).start + line.closest_index_for_x(local.x - self.gutter)
    }

    fn caret_x(&self, window: &Window) -> Pixels {
        let doc = &self.document;
        let row = doc.row();
        self.line(row, window, gpui::black())
            .x_for_index(doc.caret - doc.line(row).start)
    }

    fn reveal(&self, window: &Window) {
        let mut offset = self.scroll.offset();
        let viewport = self.scroll.bounds().size;
        let x = self.caret_x(window);
        let y = HEIGHT * self.document.row() as f32;
        offset.x = offset
            .x
            .clamp(-x, -x + (viewport.width - self.gutter - px(3.)).max(px(0.)));
        offset.y = offset
            .y
            .clamp(-y, -y + (viewport.height - HEIGHT).max(px(0.)));
        self.scroll.set_offset(offset);
    }

    fn move_to(&mut self, pos: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        self.document.move_to(pos, extend);
        self.caret_visible = true;
        self.blink = None;
        self.reveal(window);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.platform || key.modifiers.control;
        let mut extend = key.modifiers.shift;
        let doc = &self.document;
        let row = doc.row();
        let previous_x = self.preferred_x.take();
        let pos = match key.key.as_str() {
            "c" if command => {
                let selection = doc.selection();
                if !selection.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        doc.text[selection].to_owned(),
                    ));
                }
                cx.stop_propagation();
                return;
            }
            "a" if command => {
                let end = doc.text.len();
                self.document.move_to(0, false);
                extend = true;
                end
            }
            "up" | "home" if command => 0,
            "down" | "end" if command => doc.text.len(),
            "home" => doc.line(row).start,
            "end" => doc.line(row).end,
            "left" if command => doc.line(row).start,
            "right" if command => doc.line(row).end,
            "left" | "right" => doc.horizontal(key.key == "right", extend),
            "up" | "down" | "pageup" | "pagedown" => {
                let x = previous_x.unwrap_or_else(|| self.caret_x(window));
                self.preferred_x = Some(x);
                let step = if key.key.starts_with("page") {
                    (self.scroll.bounds().size.height / HEIGHT).floor().max(1.) as usize
                } else {
                    1
                };
                let next = if key.key.ends_with("up") {
                    row.saturating_sub(step)
                } else {
                    (row + step).min(doc.rows() - 1)
                };
                doc.line(next).start
                    + self
                        .line(next, window, gpui::black())
                        .closest_index_for_x(x)
            }
            _ => return,
        };
        self.move_to(pos, extend, window, cx);
        cx.stop_propagation();
    }

    fn paint(&self, bounds: Bounds<Pixels>, colors: &Palette, window: &mut Window, cx: &mut App) {
        let viewport = self.scroll.bounds();
        let doc = &self.document;
        let selection = doc.selection();
        let first = ((viewport.top() - bounds.top()) / HEIGHT).floor() as usize;
        let end = ((viewport.bottom() - bounds.top()) / HEIGHT).ceil() as usize;
        let x = bounds.left() + self.gutter;
        let caret_row = doc.row();
        for row in first..end.min(doc.rows()) {
            let y = bounds.top() + HEIGHT * row as f32;
            let line = self.line(row, window, colors.text);
            let range = doc.line(row);
            if !selection.is_empty() && selection.start <= range.end && selection.end > range.start
            {
                let start = line.x_for_index(selection.start.saturating_sub(range.start));
                let right = if selection.end > range.end {
                    line.width + px(6.)
                } else {
                    line.x_for_index(selection.end - range.start)
                };
                window.paint_quad(fill(
                    Bounds::new(point(x + start, y), size(right - start, HEIGHT)),
                    colors.selection,
                ));
            }
            let _ = line.paint(point(x, y), HEIGHT, TextAlign::Left, None, window, cx);
            if row == caret_row
                && selection.is_empty()
                && self.caret_visible
                && self.focus.is_focused(window)
            {
                let caret = x + line.x_for_index(doc.caret - range.start);
                window.paint_quad(fill(
                    Bounds::new(point(caret, y + px(1.)), size(px(1.5), HEIGHT - px(2.))),
                    colors.accent,
                ));
            }
            let left = viewport.left();
            window.paint_quad(fill(
                Bounds::new(point(left, y), size(self.gutter, HEIGHT)),
                colors.background,
            ));
            let color = if row == caret_row {
                colors.accent
            } else {
                colors.muted
            };
            let number = Self::shape(&(row + 1).to_string(), window, color);
            let _ = number.paint(
                point(left + self.gutter - number.width - px(14.), y),
                HEIGHT,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
}

impl Render for TextView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus.is_focused(window)
            && self.document.selection().is_empty()
            && self.blink.is_none()
        {
            self.blink = Some(cx.spawn(async |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.blink = None;
                    view.caret_visible = !view.caret_visible;
                    cx.notify();
                });
            }));
        }
        let colors = Palette::new(cx.global::<Settings>().theme);
        let width = self.width(window, &colors);
        let view = cx.entity();
        div()
            .id("text-view")
            .role(Role::Document)
            .aria_label(self.label.clone())
            .aria_value(self.document.text.clone())
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(colors.background)
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.preferred_x = None;
                    this.move_to(
                        this.index_at(event.position, window),
                        event.modifiers.shift,
                        window,
                        cx,
                    );
                }),
            )
            .on_drag(TextSelection(cx.entity_id()), |_, _, _, cx| {
                cx.new(|_| Empty)
            })
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<TextSelection>, window, cx| {
                    if event.drag(cx).0 == cx.entity_id() {
                        this.move_to(
                            this.index_at(event.event.position, window),
                            true,
                            window,
                            cx,
                        );
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        view.update(cx, |view, cx| view.paint(bounds, &colors, window, cx));
                    },
                )
                .w(width)
                .min_w_full()
                .h(HEIGHT * self.document.rows() as f32)
                .flex_none(),
            )
    }
}
