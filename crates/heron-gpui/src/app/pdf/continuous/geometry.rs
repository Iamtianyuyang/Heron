pub(crate) const WINDOW: usize = 3;
pub(crate) const GAP_RATIO: f32 = 64.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Position {
    pub first: usize,
    pub offset: f32,
    pub current: usize,
}

pub(crate) struct Layout<'a> {
    pub count: usize,
    pub width: f32,
    pub height: f32,
    pub inset: f32,
    pub ratio: &'a dyn Fn(usize) -> f32,
}

impl Layout<'_> {
    fn page_height(&self, page: usize) -> f32 {
        self.width * (self.ratio)(page)
    }

    fn span(&self, page: usize) -> f32 {
        self.page_height(page) + self.width / GAP_RATIO
    }

    fn visible(&self, position: Position) -> impl Iterator<Item = (usize, f32, f32)> + '_ {
        (position.first..self.count).take(WINDOW).scan(
            self.inset - position.offset,
            move |top, page| {
                let height = self.page_height(page);
                let overlap = ((*top + height).min(self.height) - top.max(0.)).max(0.);
                *top += self.span(page);
                Some((page, overlap, height))
            },
        )
    }

    pub(crate) fn neighbors(&self, position: Position, direction: i8) -> Vec<usize> {
        let mut pages = Vec::with_capacity(WINDOW - 1);
        for (page, overlap, _) in self.visible(position) {
            if overlap > 0. && page != position.current {
                pages.push(page);
            }
        }
        if direction != 0 && pages.len() < WINDOW - 1 {
            let step = isize::from(direction);
            if let Some(page) = (1..WINDOW).find_map(|distance| {
                let page = position
                    .current
                    .checked_add_signed(step * distance as isize)?;
                (page < self.count && !pages.contains(&page)).then_some(page)
            }) {
                pages.push(page);
            }
        }
        pages
    }

    fn most_visible(&self, position: Position) -> usize {
        let mut best = position.first;
        let mut largest = 0.;
        for (page, overlap, height) in self.visible(position) {
            if position.current == page && overlap >= height - 0.001 && overlap > 0. {
                return page;
            }
            if overlap > largest + 0.5 {
                best = page;
                largest = overlap;
            }
        }
        best
    }

    pub(crate) fn after_layout(&self, position: Position, locked: bool) -> Position {
        if self.height <= self.inset
            || self.width <= 0.
            || self
                .visible(position)
                .any(|(page, overlap, _)| page == position.current && overlap > 0.)
        {
            return position;
        }
        if locked {
            return Position {
                first: position.current,
                offset: 0.,
                ..position
            };
        }
        self.scroll(position, 0., false)
    }

    pub(crate) fn scroll(&self, mut position: Position, distance: f32, locked: bool) -> Position {
        if !distance.is_finite() || self.height <= 0. || self.width <= 0. || self.count == 0 {
            return position;
        }
        let mut target = position.offset + distance;
        if locked {
            let start = (position.first..position.current)
                .map(|page| self.span(page))
                .sum::<f32>();
            let end = start + self.page_height(position.current) + 2. * self.inset - self.height;
            target = target.clamp(start.min(position.offset), end.max(position.offset));
            if target == position.offset {
                return position;
            }
        }
        let threshold = (self.inset - self.width / GAP_RATIO).max(0.);
        while distance < 0. && target < threshold && position.first > 0 {
            if locked && position.current - position.first == WINDOW - 1 {
                break;
            }
            position.first -= 1;
            target += self.span(position.first);
        }
        let mut at_end = false;
        loop {
            if self.count - position.first <= WINDOW && distance > 0. {
                let last = self.count - 1;
                let bottom = (position.first..last)
                    .map(|page| self.span(page))
                    .sum::<f32>()
                    + self.page_height(last)
                    + 2. * self.inset
                    - self.height;
                let limit = bottom.max(position.offset);
                if target >= limit {
                    target = limit;
                    at_end = true;
                }
            }
            if position.first + 1 == self.count {
                break;
            }
            let span = self.span(position.first);
            if target < span + threshold || locked && position.first == position.current {
                break;
            }
            target -= span;
            position.first += 1;
            position.offset = 0.;
        }
        if position.first + 1 == self.count {
            target = target.min(self.page_height(position.first) + 2. * self.inset - self.height);
        }
        position.offset = target.max(0.);
        if !locked {
            position.current = if at_end {
                self.count - 1
            } else if position.first == 0 && position.offset == 0. {
                0
            } else {
                self.most_visible(position)
            };
        }
        position
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Position = Position {
        first: 0,
        current: 0,
        offset: 0.,
    };

    fn letter() -> Layout<'static> {
        Layout {
            count: 25,
            width: 927.,
            height: 928.,
            inset: 16.,
            ratio: &|_| 792. / 612.,
        }
    }

    #[test]
    fn cross_page_keeps_the_residual_and_visible_neighbors() {
        let book = letter();
        assert!(book.neighbors(START, 0).is_empty());
        assert_eq!(book.neighbors(START, 1), [1]);
        let both = book.scroll(START, 860., false);
        assert_eq!((both.first, both.current), (0, 1));
        assert_eq!(book.neighbors(both, 1), [0, 2]);
        assert_eq!(book.neighbors(both, -1), [0]);
        let next = book.scroll(both, 400., false);
        assert_eq!((next.first, next.current), (1, 1));
        assert!((next.offset - (1260. - 927. * 792. / 612. - 927. / 64.)).abs() < 0.001);
        let back = book.scroll(next, -400., false);
        assert!((back.offset - both.offset).abs() < 0.001);
        assert_eq!(book.scroll(back, -900., false), START);
    }

    #[test]
    fn page_sizes_drive_visibility_with_half_pixel_tolerance() {
        let book = Layout {
            width: 640.,
            height: 500.,
            ratio: &|page| if page == 0 { 0.5 } else { 1.5 },
            ..letter()
        };
        assert_eq!(book.scroll(START, 91.2, false).current, 0);
        assert_eq!(book.scroll(START, 91.3, false).current, 1);
        assert_eq!(book.scroll(START, 360., false).offset, 30.);
        assert_eq!(book.scroll(START, 1340., false).first, 2);
        let tall = Layout {
            height: 940.,
            ..book
        };
        assert_eq!(tall.scroll(START, 10., false).current, 0);
    }

    #[test]
    fn frozen_page_scrolls_locally_without_snapping_an_edge() {
        let book = letter();
        let bottom = book.scroll(START, 5000., true);
        assert_eq!(bottom.current, 0);
        assert!((bottom.offset - (book.page_height(0) - 896.)).abs() < 0.001);
        let both = book.scroll(START, 860., false);
        assert_eq!(book.scroll(both, -5000., true), both);
        let moved = book.scroll(both, 5000., true);
        assert_eq!((moved.first, moved.current), (1, 1));
        assert!((moved.offset - bottom.offset).abs() < 0.001);
    }

    #[test]
    fn extremes_reach_the_last_and_first_pages() {
        for width in [180., 463.5, 2781.] {
            let book = Layout {
                width,
                count: 500,
                ..letter()
            };
            let last = book.scroll(START, 5e6, false);
            assert_eq!(last.current, 499);
            assert_eq!(book.scroll(last, -5e6, false), START);
            assert_eq!(book.scroll(last, f32::NAN, false), last);
        }
    }

    #[test]
    fn short_steps_reach_both_edges_even_when_three_pages_fit() {
        for width in [180., 463.5, 927., 2781.] {
            let book = Layout { width, ..letter() };
            let mut position = START;
            for _ in 0..5000 {
                position = book.scroll(position, 20., false);
            }
            assert_eq!(position.current, 24);
            let end = book.scroll(position, 20., false);
            assert_eq!(position, end);
            let total = (position.first..24)
                .map(|page| book.span(page))
                .sum::<f32>()
                + book.page_height(24);
            assert!((position.offset - (total + 32. - book.height).max(0.)).abs() < 0.01);
            for _ in 0..5000 {
                position = book.scroll(position, -20., false);
            }
            assert_eq!(position, START);
        }
    }

    #[test]
    fn legacy_reader_boundary_and_return() {
        let book = Layout {
            width: 896.,
            inset: 0.,
            ratio: &|_| 943. * 792. / 612. / 896.,
            ..letter()
        };
        let fourth = Position {
            first: 3,
            current: 3,
            offset: 0.,
        };
        assert_eq!(book.scroll(fourth, 763.4, false).current, 3);
        let fifth = book.scroll(fourth, 766., false);
        assert_eq!(fifth.current, 4);
        assert_eq!(book.scroll(fifth, -766., false), fourth);
    }

    #[test]
    fn layout_preserves_clicks_and_reanchors_after_zoom() {
        let book = letter();
        let clicked = Position {
            first: 0,
            current: 1,
            offset: 610.,
        };
        assert_eq!(book.after_layout(clicked, false), clicked);
        let enlarged = Layout {
            width: 1854.,
            ..book
        };
        let scaled = Position {
            offset: 1220.,
            ..clicked
        };
        assert_eq!(enlarged.after_layout(scaled, false).current, 0);
        let editing = enlarged.after_layout(scaled, true);
        assert_eq!((editing.current, editing.first, editing.offset), (1, 1, 0.));
    }
}
