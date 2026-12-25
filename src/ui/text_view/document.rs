use std::ops::Range;

use gpui::SharedString;

pub(super) struct Document {
    pub text: SharedString,
    starts: Vec<usize>,
    pub caret: usize,
    anchor: usize,
}

impl Document {
    pub fn new(text: String) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self {
            text: text.into(),
            starts,
            caret: 0,
            anchor: 0,
        }
    }

    pub fn rows(&self) -> usize {
        self.starts.len()
    }

    pub fn row(&self) -> usize {
        self.starts.partition_point(|&start| start <= self.caret) - 1
    }

    pub fn line(&self, row: usize) -> Range<usize> {
        let end = self
            .starts
            .get(row + 1)
            .map_or(self.text.len(), |next| next - 1);
        self.starts[row]..end
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn move_to(&mut self, offset: usize, extend: bool) {
        self.caret = offset;
        if !extend {
            self.anchor = offset;
        }
    }

    pub fn horizontal(&self, right: bool, extend: bool) -> usize {
        let selected = self.selection();
        if !extend && !selected.is_empty() {
            if right { selected.end } else { selected.start }
        } else if right {
            self.text
                .ceil_char_boundary((self.caret + 1).min(self.text.len()))
        } else {
            self.text.floor_char_boundary(self.caret.saturating_sub(1))
        }
    }
}

#[test]
fn navigation_and_selection_use_byte_boundaries_and_keep_newlines() {
    let mut doc = Document::new("я\n\n😀\n".into());
    assert_eq!(doc.rows(), 4);
    for (offset, row) in [(2, 0), (3, 1), (4, 2), (8, 2), (9, 3)] {
        doc.move_to(doc.horizontal(true, true), true);
        assert_eq!((doc.caret, doc.row()), (offset, row));
    }
    assert_eq!(&doc.text[doc.selection()], "я\n\n😀\n");
    assert_eq!(doc.line(3), 9..9);
    assert_eq!(doc.horizontal(false, false), 0);
    doc.move_to(8, false);
    doc.move_to(doc.horizontal(false, true), true);
    assert_eq!(&doc.text[doc.selection()], "😀");
    assert_eq!(doc.horizontal(true, false), 8);
    assert_eq!(Document::new(String::new()).line(0), 0..0);
}
