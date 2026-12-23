use gpui::{Context, Div, div, prelude::*, px};
use jiff::{Timestamp, ToSpan, civil::Date, tz::Offset};

use super::{Filters, Opsman, Query, button};
use crate::i18n::{self, Language};

#[derive(Default)]
pub(super) struct Calendar {
    month: Date,
    start: Option<Date>,
}

impl Calendar {
    pub fn new(query: &Query) -> Self {
        let day = match query {
            Query::Dates(from, _) => *from,
            _ => Offset::UTC.to_datetime(Timestamp::now()).date(),
        };
        Self {
            month: day.first_of_month(),
            start: None,
        }
    }

    fn pick(&mut self, day: Date) -> Option<Query> {
        if let Some(first) = self.start.take() {
            Some(Query::Dates(first.min(day), first.max(day)))
        } else {
            self.start = Some(day);
            None
        }
    }
}

impl Opsman {
    pub(super) fn calendar(
        &self,
        index: usize,
        filters: &Filters,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = &self.colors;
        let month = filters.calendar.month;
        let start = filters.calendar.start;
        let month_button = |delta: i32, icon: &'static str, label, cx: &mut Context<Self>| {
            button(("month", (delta + 12) as usize), colors, lang.get(label))
                .size(px(26.))
                .text_sm()
                .child(icon)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Ok(next) = month.checked_add(delta.months()) {
                        this.update_filters(cx, |f| f.calendar.month = next);
                    }
                }))
        };
        let nav = div()
            .flex()
            .items_center()
            .justify_between()
            .child(month_button(-12, "«", i18n::PREV_YEAR, cx))
            .child(month_button(-1, "‹", i18n::PREV_MONTH, cx))
            .child(month.strftime("%Y-%m").to_string())
            .child(month_button(1, "›", i18n::NEXT_MONTH, cx))
            .child(month_button(12, "»", i18n::NEXT_YEAR, cx));
        let mut grid = div()
            .grid()
            .grid_cols(7)
            .children(
                lang.get(i18n::WEEKDAYS)
                    .split_whitespace()
                    .map(|name| div().text_center().text_color(colors.muted).child(name)),
            )
            .children((0..month.weekday().to_monday_zero_offset()).map(|_| div()));
        for n in 1..=month.days_in_month() {
            let day = Date::new(month.year(), month.month(), n).expect("day within month");
            let selected = match start {
                Some(date) => date == day,
                None => {
                    matches!(filters.fields[index].query, Query::Dates(a, b) if a <= day && day <= b)
                }
            };
            grid = grid.child(
                button(("day", n as usize), colors, day.to_string())
                    .h(px(26.))
                    .aria_selected(selected)
                    .when(selected, |b| {
                        b.bg(colors.selection).text_color(colors.selected_text)
                    })
                    .child(n.to_string())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let mut done = false;
                        this.update_filters(cx, |f| {
                            if let Some(range) = f.calendar.pick(day) {
                                f.fields[index].query = range;
                                f.open = None;
                                done = true;
                            }
                        });
                        if done {
                            window.focus(&this.focus, cx);
                        }
                    })),
            );
        }
        let hint = if let Some(day) = start {
            format!("{} · {day}", lang.get(i18n::END_DATE))
        } else {
            lang.get(i18n::START_DATE).to_owned()
        };
        div().w(px(252.)).child(nav).child(grid).child(
            div()
                .mt_1()
                .text_center()
                .text_color(colors.muted)
                .child(hint),
        )
    }
}

#[test]
fn two_clicks_commit_an_inclusive_range_in_either_order() {
    use jiff::civil::date;
    let a = date(2024, 2, 29);
    let b = date(2024, 3, 1);
    let mut calendar = Calendar::new(&Query::Dates(a, b));
    assert_eq!(calendar.month, date(2024, 2, 1));
    for (first, last) in [(a, b), (b, a), (a, a)] {
        assert!(calendar.pick(first).is_none());
        assert!(
            matches!(calendar.pick(last), Some(Query::Dates(start, end)) if start == first.min(last) && end == first.max(last))
        );
    }
}
