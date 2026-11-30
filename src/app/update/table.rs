use super::super::*;

impl AppState {
    pub(super) fn handle_set_chart_mode(&mut self, mode: ChartMode) {
        self.chart_mode = mode;
        self.hovered_chart = None;
    }

    pub(super) fn handle_set_breakdown_mode(&mut self, mode: BreakdownMode) {
        self.breakdown_mode = mode;
    }

    pub(super) fn handle_hover_breakdown(&mut self, category: Option<String>) {
        self.hovered_breakdown = category;
    }

    pub(super) fn handle_hover_chip(&mut self, chip: Option<ChipHover>) {
        self.hovered_chip = chip;
    }

    pub(super) fn handle_hover_chart(&mut self, hover: Option<ChartHover>) {
        self.hovered_chart = hover;
    }

    pub(super) fn handle_hover_price_history(&mut self, hover: Option<HistoryHover>) {
        self.hovered_history = hover;
    }

    pub(super) fn handle_filter_by_category(&mut self, category: String) {
        if self.filters.category.as_deref() == Some(category.as_str()) {
            self.filters.category = None;
            self.set_message("Showing all categories", self.now);
        } else {
            // "Every tracked item of that sort" means dropping the other narrowings:
            // tab chip, search text, minimum value and tab filter.
            self.filters.clear();
            self.filters.category = Some(category.clone());
            self.set_message(format!("Showing {category}"), self.now);
        }
        self.selected_tab = None;
        self.search.clear();
        self.search_focused = false;
        self.view = ViewMode::Tabs;
        self.scroll = 0;
        self.row_cursor = 0;
    }

    pub(super) fn handle_set_range(&mut self, range: Range) {
        self.range = range;
        self.hovered_chart = None;
    }

    pub(super) fn handle_set_view(&mut self, view: ViewMode) {
        self.view = view;
        self.scroll = 0;
        self.hovered_chart = None;
    }

    pub(super) fn handle_select_tab(&mut self, tab: Option<String>) {
        self.selected_tab = tab;
        self.filters.tab = None;
        self.scroll = 0;
        self.row_cursor = 0;
        self.hovered_chart = None;
    }

    pub(super) fn handle_cycle_tab(&mut self, delta: i32) {
        let mut choices: Vec<Option<String>> = vec![None];
        choices.extend(self.data.tabs.iter().map(|tab| Some(tab.name.clone())));
        let next = next_choice(&choices, self.selected_tab.as_ref(), delta);
        self.selected_tab = next;
        self.filters.tab = None;
        self.scroll = 0;
        self.row_cursor = 0;
        self.hovered_chart = None;
    }

    pub(super) fn handle_sort(&mut self, column: SortColumn) {
        if self.sort.column == column {
            self.sort.descending = !self.sort.descending;
        } else {
            self.sort = SortState {
                column,
                descending: column.numeric(),
            };
        }
    }

    pub(super) fn handle_cycle_sort(&mut self) {
        let next = match self.sort.column {
            SortColumn::Name => SortColumn::Tab,
            SortColumn::Tab => SortColumn::Quantity,
            SortColumn::Quantity => SortColumn::Price,
            SortColumn::Price => SortColumn::Total,
            SortColumn::Total => SortColumn::Name,
        };
        self.sort = SortState {
            column: next,
            descending: next.numeric(),
        };
    }

    pub(super) fn handle_reverse_sort(&mut self) {
        self.sort.descending = !self.sort.descending;
    }

    pub(super) fn handle_toggle_row(&mut self, name: String, tab: String) {
        let key = (name, tab);
        if !self.excluded.remove(&key) {
            self.excluded.insert(key);
        }
    }

    pub(super) fn handle_toggle_all(&mut self) {
        let visible: Vec<(String, String)> = self
            .visible_items()
            .iter()
            .map(|item| (item.name.clone(), item.tab.clone()))
            .collect();
        let all_included = visible.iter().all(|key| !self.excluded.contains(key));
        for key in visible {
            if all_included {
                self.excluded.insert(key);
            } else {
                self.excluded.remove(&key);
            }
        }
    }

    pub(super) fn handle_move_cursor(&mut self, delta: i32) {
        if self.view == ViewMode::Snapshots {
            let mut points: Vec<SnapshotPoint> = self
                .series()
                .iter()
                .filter(|point| point.taken_at <= self.now)
                .cloned()
                .collect();
            points.sort_by_key(|point| point.taken_at);
            if points.is_empty() {
                self.selected_snapshot = None;
            } else {
                let current = self
                    .selected_snapshot
                    .and_then(|id| points.iter().position(|point| point.id == id))
                    .unwrap_or(points.len() - 1);
                let next = (current as i32 + delta).clamp(0, points.len() as i32 - 1) as usize;
                self.selected_snapshot = Some(points[next].id);
            }
            return;
        }
        let len = self.visible_items().len();
        if len == 0 {
            self.row_cursor = 0;
        } else {
            let current = self.row_cursor as i32 + delta;
            self.row_cursor = current.clamp(0, len as i32 - 1) as usize;
            if self.row_cursor >= self.scroll + 10 {
                self.scroll = self.row_cursor.saturating_sub(9);
            } else if self.row_cursor < self.scroll {
                self.scroll = self.row_cursor;
            }
        }
    }

    pub(super) fn handle_toggle_cursor(&mut self) {
        if let Some(item) = self.visible_items().get(self.row_cursor) {
            update(self, Action::ToggleRow(item.name.clone(), item.tab.clone()));
        }
    }

    pub(super) fn handle_select_row(&mut self, index: usize) {
        self.row_cursor = index;
        if let Some(item) = self.visible_items().get(index) {
            let name = item.name.clone();
            self.pending_clipboard = Some(name.clone());
            self.set_message(format!("Copied {name}"), self.now);
        }
    }

    pub(super) fn handle_open_price_history(&mut self, index: usize) {
        let items = self.visible_items();
        let Some(item) = items.get(index) else {
            return;
        };
        let league = self
            .historical
            .as_ref()
            .map(|snapshot| snapshot.league.clone())
            .unwrap_or_else(|| self.league.clone());
        let request = crate::history::HistoryRequest {
            game: self.game,
            league,
            item_name: item.name.clone(),
            category: item.category.clone(),
            unit_price_chaos: item.unit_price_chaos,
            chaos_per_divine: self.view_rate(),
            now: self.now,
            reference: self.prices.history_for(&item.name).cloned(),
        };
        self.history_generation = self.history_generation.wrapping_add(1);
        self.hovered_history = None;
        let generation = self.history_generation;
        let key = request.cache_key();
        let cached = self
            .history_cache
            .get(&key)
            .filter(|(fetched_at, _)| self.now.saturating_sub(*fetched_at) < HISTORY_CACHE_TTL_MS)
            .map(|(_, history)| history.clone());
        self.pending_history = None;
        if let Some(history) = cached {
            self.price_history = Some(PriceHistoryPopup {
                request,
                generation,
                phase: HistoryPhase::Loaded(history),
            });
        } else {
            self.pending_history = Some(request.clone());
            self.price_history = Some(PriceHistoryPopup {
                request,
                generation,
                phase: HistoryPhase::Loading,
            });
        }
    }

    pub(super) fn handle_close_price_history(&mut self) {
        self.price_history = None;
        self.pending_history = None;
        self.hovered_history = None;
    }

    pub(super) fn handle_retry_price_history(&mut self) {
        let Some(popup) = self.price_history.as_ref() else {
            return;
        };
        self.history_generation = self.history_generation.wrapping_add(1);
        self.hovered_history = None;
        let generation = self.history_generation;
        let request = popup.request.clone();
        self.price_history = Some(PriceHistoryPopup {
            request: request.clone(),
            generation,
            phase: HistoryPhase::Loading,
        });
        self.pending_history = Some(request);
    }

    pub(super) fn handle_scroll_by(&mut self, delta: i32) {
        let len = self.visible_items().len();
        let next = self.scroll as i32 + delta;
        self.scroll = next.clamp(0, len.saturating_sub(1) as i32) as usize;
    }

    pub(super) fn handle_scroll_top(&mut self) {
        self.scroll = 0;
    }

    pub(super) fn handle_scroll_bottom(&mut self) {
        self.scroll = self.visible_items().len().saturating_sub(1);
    }

    pub(super) fn handle_focus_search(&mut self) {
        self.search_focused = true;
        self.filters_open = false;
    }

    pub(super) fn handle_blur_search(&mut self) {
        self.search_focused = false;
    }

    pub(super) fn handle_search_input(&mut self, character: char) {
        self.search.push(character);
        self.scroll = 0;
        self.row_cursor = 0;
    }

    pub(super) fn handle_search_backspace(&mut self) {
        self.search.pop();
        self.scroll = 0;
        self.row_cursor = 0;
    }

    pub(super) fn handle_toggle_filters(&mut self) {
        self.filters_open = !self.filters_open;
        self.search_focused = false;
        if self.filters_open {
            self.settings_open = false;
            self.tracker_open = false;
            self.league_picker_open = false;
            self.regex_open = false;
            self.filters.min_input = if self.filters.min_total_chaos > 0.0 {
                format!("{}", self.filters.min_total_chaos)
            } else {
                String::new()
            };
        }
    }

    pub(super) fn handle_history_noop(&mut self) {}
}
