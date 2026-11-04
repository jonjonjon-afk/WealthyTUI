//! Hit-test registry filled while rendering. M4 turns mouse events into actions with this; M3 only
//! registers the rectangles so the wiring is already testable.

use ratatui::layout::Rect;

#[derive(Debug, Clone, Default)]
pub struct HitRegistry<A> {
    entries: Vec<(Rect, A)>,
}

impl<A> HitRegistry<A> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Register a clickable rectangle. Later registrations win when rectangles overlap.
    pub fn push(&mut self, area: Rect, action: A) {
        if area.width > 0 && area.height > 0 {
            self.entries.push((area, action));
        }
    }

    /// Topmost action at a terminal cell.
    pub fn find(&self, column: u16, row: u16) -> Option<&A> {
        self.entries
            .iter()
            .rev()
            .find(|(area, _)| {
                column >= area.x
                    && column < area.x.saturating_add(area.width)
                    && row >= area.y
                    && row < area.y.saturating_add(area.height)
            })
            .map(|(_, action)| action)
    }

    /// True if a specific action's rectangle contains the point, regardless of what is on top.
    /// Wheel events use this so hovering a table row still scrolls the table.
    pub fn contains_action(&self, column: u16, row: u16, action: &A) -> bool
    where
        A: PartialEq,
    {
        self.entries.iter().any(|(area, candidate)| {
            candidate == action
                && column >= area.x
                && column < area.x.saturating_add(area.width)
                && row >= area.y
                && row < area.y.saturating_add(area.height)
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &(Rect, A)> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_registered_action() {
        let mut hits = HitRegistry::new();
        hits.push(Rect::new(1, 2, 5, 1), "button");
        assert_eq!(hits.find(1, 2), Some(&"button"));
        assert_eq!(hits.find(5, 2), Some(&"button"));
        assert_eq!(hits.find(6, 2), None);
        assert_eq!(hits.find(1, 1), None);
    }

    #[test]
    fn first_and_last_cells_are_inside_and_one_past_is_outside() {
        let mut hits = HitRegistry::new();
        hits.push(Rect::new(0, 0, 10, 5), "area");
        assert_eq!(hits.find(0, 0), Some(&"area"), "first cell");
        assert_eq!(hits.find(9, 4), Some(&"area"), "last cell");
        assert_eq!(hits.find(10, 4), None, "one column past");
        assert_eq!(hits.find(9, 5), None, "one row past");
        assert_eq!(hits.find(10, 5), None, "one cell diagonally past");
    }

    #[test]
    fn a_modal_control_wins_over_the_full_screen_background() {
        let mut hits = HitRegistry::new();
        hits.push(Rect::new(0, 0, 80, 24), "close");
        hits.push(Rect::new(30, 10, 10, 1), "inside");
        assert_eq!(hits.find(35, 10), Some(&"inside"));
        assert_eq!(hits.find(5, 5), Some(&"close"));
        assert_eq!(hits.find(29, 10), Some(&"close"));
        assert_eq!(hits.find(40, 10), Some(&"close"));
    }

    #[test]
    fn overlapping_rectangles_use_the_topmost() {
        let mut hits = HitRegistry::new();
        hits.push(Rect::new(0, 0, 10, 10), "background");
        hits.push(Rect::new(2, 2, 3, 3), "foreground");
        assert_eq!(hits.find(3, 3), Some(&"foreground"));
        assert_eq!(hits.find(8, 8), Some(&"background"));
    }

    #[test]
    fn empty_rectangles_are_ignored() {
        let mut hits = HitRegistry::new();
        hits.push(Rect::new(0, 0, 0, 3), "zero-width");
        assert!(hits.is_empty());
    }
}
