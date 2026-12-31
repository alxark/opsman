use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, Role, ShapedLine,
    TextAlign, TextRun, UTF16Selection, Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::{config::Settings, i18n::Text, ui::Palette};

pub(in crate::ui) struct Changed;

pub(in crate::ui) struct Input {
    label: Text,
    hint: Text,
    pub(in crate::ui) focus: FocusHandle,
    pub text: String,
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
    layout: Option<(ShapedLine, Pixels)>,
}

impl EventEmitter<Changed> for Input {}

// GPUI's platform text services use UTF-16 offsets; the editor uses UTF-8 byte indices.
fn byte_index(text: &str, mut units: usize) -> usize {
    for (index, ch) in text.char_indices() {
        if units == 0 {
            return index;
        }
        units = units.saturating_sub(ch.len_utf16());
    }
    text.len()
}

impl Input {
    pub fn new(label: Text, hint: Text, cx: &mut Context<Self>) -> Self {
        Self {
            label,
            hint,
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            anchor: 0,
            caret: 0,
            marked: None,
            layout: None,
        }
    }

    pub fn with_selected_text(mut self, text: String) -> Self {
        self.caret = text.len();
        self.text = text;
        self
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(Some(0..self.text.encode_utf16().count()), "", window, cx);
        window.focus(&self.focus, cx);
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn utf16(&self, range: Range<usize>) -> Range<usize> {
        self.text[..range.start].encode_utf16().count()
            ..self.text[..range.end].encode_utf16().count()
    }

    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        byte_index(&self.text, range.start.min(range.end))..byte_index(&self.text, range.end)
    }

    fn index_at(&self, x: Pixels) -> usize {
        self.layout
            .as_ref()
            .filter(|(line, _)| line.text.as_ref() == self.text)
            .map_or(0, |(line, left)| line.closest_index_for_x(x - *left))
    }

    fn move_to(&mut self, pos: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        self.caret = pos;
        if !extend {
            self.anchor = pos;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> Range<usize> {
        let bytes = range
            .map(|r| self.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection());
        let text = text.split(['\r', '\n']).next().unwrap_or_default();
        let inserted = bytes.start..bytes.start + text.len();
        self.text.replace_range(bytes, text);
        self.caret = inserted.end;
        self.anchor = self.caret;
        inserted
    }

    fn changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(Changed);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.platform || key.modifiers.control;
        let selection = self.selection();
        let previous = self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.caret
            + self.text[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key.key.as_str() {
            "a" if command => {
                self.anchor = 0;
                self.move_to(self.text.len(), true, window, cx);
            }
            "c" | "x" if command => {
                if !selection.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.text[selection].to_owned(),
                    ));
                    if key.key == "x" {
                        self.replace_text_in_range(None, "", window, cx);
                    }
                }
            }
            "v" if command => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            "left" | "right" | "home" | "end" => {
                let collapse = !selection.is_empty() && !key.modifiers.shift;
                let pos = match key.key.as_str() {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" if command => 0,
                    "right" if command => self.text.len(),
                    "left" if collapse => selection.start,
                    "right" if collapse => selection.end,
                    "left" => previous,
                    _ => next,
                };
                self.move_to(pos, key.modifiers.shift, window, cx);
            }
            "backspace" | "delete" => {
                if selection.is_empty() {
                    self.anchor = if key.key == "backspace" {
                        previous
                    } else {
                        next
                    };
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.bytes(range);
        *actual = Some(self.utf16(bytes.clone()));
        Some(self.text[bytes].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16(self.selection()),
            reversed: self.anchor > self.caret,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|range| self.utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(range, text);
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inserted = self.replace(range, text);
        if let Some(range) = selection {
            let text = &self.text[inserted.clone()];
            self.anchor = inserted.start + byte_index(text, range.start);
            self.caret = inserted.start + byte_index(text, range.end);
        }
        self.marked = (!inserted.is_empty()).then_some(inserted);
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, left) = self.layout.as_ref()?;
        if line.text.as_ref() != self.text {
            return Some(bounds);
        }
        let bytes = self.bytes(range);
        Some(Bounds::from_corners(
            point(*left + line.x_for_index(bytes.start), bounds.top()),
            point(*left + line.x_for_index(bytes.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        pos: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.text[..self.index_at(pos.x)].encode_utf16().count())
    }
}

impl Render for Input {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = *cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let hint = settings.language.get(self.hint);
        let entity = cx.entity();
        div()
            .id("filter-input")
            .track_focus(&self.focus)
            .role(Role::TextInput)
            .aria_label(settings.language.get(self.label))
            .aria_value(self.text.clone())
            .aria_placeholder(hint)
            .size_full()
            .rounded_md()
            .bg(colors.background)
            .border_1()
            .border_color(gpui::transparent_black())
            .focus(|s| s.border_color(colors.accent))
            .px_2()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.move_to(
                        this.index_at(event.position.x),
                        event.modifiers.shift,
                        window,
                        cx,
                    );
                }),
            )
            .on_mouse_move(
                cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                    if event.dragging() && this.focus.is_focused(window) {
                        this.move_to(this.index_at(event.position.x), true, window, cx);
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let input = entity.read(cx);
                        let focus = input.focus.clone();
                        let empty = input.text.is_empty();
                        let text = if empty { hint } else { input.text.as_str() };
                        let style = window.text_style();
                        let run = TextRun {
                            len: text.len(),
                            font: style.font(),
                            color: if empty { colors.muted } else { colors.text }.into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            text.to_owned().into(),
                            style.font_size.to_pixels(window.rem_size()),
                            &[run],
                            None,
                        );
                        let caret = line.x_for_index(input.caret);
                        let left = bounds.left() - (caret - bounds.size.width + px(2.)).max(px(0.));
                        let selection = input.selection();
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        if focus.is_focused(window) {
                            let start = line.x_for_index(selection.start);
                            let width = line.x_for_index(selection.end) - start;
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(left + start, bounds.top() + px(4.)),
                                    size(width.max(px(1.5)), bounds.size.height - px(8.)),
                                ),
                                if selection.is_empty() {
                                    colors.accent
                                } else {
                                    colors.selection
                                },
                            ));
                        }
                        let _ = line.paint(
                            point(left, bounds.top()),
                            bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        entity.update(cx, |input, _| input.layout = Some((line, left)));
                    },
                )
                .size_full(),
            )
    }
}

#[test]
fn native_offsets_never_split_utf8_characters() {
    assert_eq!(
        [0, 1, 2, 3, 4, 5].map(|i| byte_index("я😀b", i)),
        [0, 2, 6, 6, 7, 7]
    );
}
