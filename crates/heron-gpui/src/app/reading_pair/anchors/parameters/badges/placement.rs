use super::*;

impl Badges {
    fn code_rows(&mut self, view: Rect, height: f32) {
        let mut rows = BTreeMap::<Pixels, Vec<usize>>::new();
        for (i, item) in self.endpoints.iter().enumerate() {
            if !item.paper && item.mark.root.is_some() && item.word.size.height <= px(height) {
                rows.entry(item.word.top()).or_default().push(i);
            }
        }
        for (_, mut items) in rows.into_iter().filter(|(_, items)| items.len() > 1) {
            items.sort_by_key(|&i| self.endpoints[i].word.left());
            let words: Vec<_> = items.iter().map(|&i| self.endpoints[i].word).collect();
            let width = items
                .iter()
                .map(|&i| self.endpoints[i].width())
                .max()
                .unwrap();
            let frame = words.iter().copied().reduce(|a, b| a.union(&b)).unwrap();
            let Some(places) = tracks::aligned(&words, width, frame, |rect| {
                let clear = rect.dilate(px(1.));
                clear.is_contained_within(&view)
                    && !self.occupied.iter().any(|prior| prior.intersects(&clear))
            }) else {
                continue;
            };
            for (index, chip) in items.into_iter().zip(places) {
                self.endpoints[index].chip = Some(chip);
                self.occupied.push(chip.dilate(px(2.)));
            }
        }
    }

    fn paper_groups(&mut self, app: &HeronApp, image: &RenderImage, page: PageLayout) {
        let Some((pair, session)) = app.reading_pair.as_ref().zip(app.session.as_ref()) else {
            return;
        };
        let mut groups = BTreeMap::<usize, Vec<usize>>::new();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if let Some(root) = endpoint.mark.root.filter(|_| endpoint.paper) {
                groups.entry(root).or_default().push(index);
            }
        }
        if groups.is_empty() {
            return;
        }
        let outer: Vec<_> = app
            .page_frames()
            .filter(|(_, id, _)| !app.has_reading_label(id))
            .map(|(area, id, _)| (page.area(area), id))
            .collect();
        for (root, mut items) in groups {
            let Some(region) = session.registry().file.regions.get(root) else {
                continue;
            };
            let Some(area) = pair.anchors.displayed_area(region) else {
                continue;
            };
            let frame = page.area(area).intersect(&page.visible);
            items.sort_by_key(|&i| self.endpoints[i].mark.number);
            let words: Vec<_> = items.iter().map(|&i| self.endpoints[i].word).collect();
            let width = items
                .iter()
                .map(|&i| self.endpoints[i].width())
                .max()
                .unwrap();
            let Some(places) = tracks::aligned(&words, width, frame, |rect| {
                let mut clear = rect.dilate(px(1.));
                clear.origin.y -= px(3.5);
                clear.size.height += px(3.5);
                clear.is_contained_within(&page.visible)
                    && !outer
                        .iter()
                        .any(|(other, id)| *id != region.id && other.intersects(&clear))
                    && !self.occupied.iter().any(|prior| prior.intersects(&clear))
                    && layout::blank(image, page.page, clear)
            }) else {
                continue;
            };
            for (index, chip) in items.into_iter().zip(places) {
                self.endpoints[index].chip = Some(chip);
                self.occupied.push(chip.dilate(px(2.)));
            }
        }
    }

    pub(in crate::app::reading_pair::anchors::parameters) fn position(
        &mut self,
        app: &HeronApp,
        page: PageLayout,
    ) {
        if self.endpoints.is_empty() {
            return;
        }
        let Some(pdf) = app.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
            return;
        };
        let Some(image) = pdf.pages.get(&pdf.current_page) else {
            return;
        };
        let code_view = app.reserve_code_rows(&mut self.occupied);
        // Reserve text, not the entire interior of a multi-line excerpt.
        // The glyphs themselves are also protected by the PDF and row masks.
        for target in &self.endpoints {
            if target.word.size.height <= px(28.) {
                self.occupied.push(target.word);
            } else {
                self.occupied.push(Bounds::new(
                    target.word.origin,
                    size(px(2.), target.word.size.height),
                ));
            }
        }
        let Some(pair) = &app.reading_pair else {
            return;
        };
        let mut cache = pair.anchors.badge_layout.borrow_mut();
        let gutter = pair.anchors.gutter_space;
        let view = Some((image.id, page, code_view, gutter));
        if cache.view == view
            && cache.obstacles == self.occupied
            && cache.labels.len() == self.endpoints.len()
            && cache
                .labels
                .iter()
                .zip(&self.endpoints)
                .all(|(&(paper, mark, _), target)| (paper, mark) == (target.paper, target.mark))
        {
            for (target, &(_, _, label)) in self.endpoints.iter_mut().zip(&cache.labels) {
                target.chip = label;
            }
            return;
        }
        cache.view = view;
        cache.obstacles.clone_from(&self.occupied);
        cache.labels.clear();
        let height = app.editor_wrap.row_height();
        self.paper_groups(app, image, page);
        self.code_rows(code_view, height);
        for target in &mut self.endpoints {
            if target.chip.is_some() {
                cache.labels.push((target.paper, target.mark, target.chip));
                continue;
            }
            let width = target.width();
            let view = if target.paper {
                page.visible
            } else {
                code_view
            };
            let clear = |rect: Rect| !self.occupied.iter().any(|other| rect.intersects(other));
            let aligned = if !target.paper && target.mark.root.is_some() {
                layout::above_token(target.word, view, width, height, clear).or_else(|| {
                    layout::gutter(
                        target.word,
                        app.editor_scroll.bounds(),
                        gutter,
                        width,
                        height,
                        clear,
                    )
                })
            } else {
                None
            };
            let chip = aligned.or_else(|| {
                layout::nearest(target.word, view, width, target.paper, |rect| {
                    clear(rect) && (!target.paper || layout::blank(image, page.page, rect))
                })
            });
            if let Some(rect) = chip {
                self.occupied.push(rect.dilate(px(2.)));
                target.chip = Some(rect);
            }
            cache.labels.push((target.paper, target.mark, chip));
        }
    }
}
