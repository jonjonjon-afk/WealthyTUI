//! Ordered modifier selections shared by the regex builders.
//!
//! Tablets and waystones both keep a list of selected modifiers together with an optional roll
//! value, and both preserve click order because the generated regex follows it. The exclusivity
//! rules (wanted vs unwanted, for example) stay in the builders that own them.

use std::ops::Deref;

/// One selected modifier: a token id and the roll value the user typed, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub id: i64,
    pub value: Option<u32>,
}

/// A selection list that keeps insertion (click) order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionList {
    entries: Vec<Selection>,
}

impl SelectionList {
    pub fn new() -> Self {
        Self::default()
    }

    /// Select the id, or deselect it when it is already selected. Selection order is preserved.
    pub fn toggle(&mut self, id: i64) {
        match self.position(id) {
            Some(index) => {
                self.entries.remove(index);
            }
            None => self.entries.push(Selection { id, value: None }),
        }
    }

    pub fn contains(&self, id: i64) -> bool {
        self.position(id).is_some()
    }

    pub fn remove(&mut self, id: i64) {
        self.entries.retain(|entry| entry.id != id);
    }

    pub fn get(&self, id: i64) -> Option<&Selection> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn get_mut(&mut self, id: i64) -> Option<&mut Selection> {
        self.entries.iter_mut().find(|entry| entry.id == id)
    }

    pub fn value(&self, id: i64) -> Option<u32> {
        self.get(id).and_then(|entry| entry.value)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn position(&self, id: i64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }
}

impl Deref for SelectionList {
    type Target = [Selection];

    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl<'a> IntoIterator for &'a SelectionList {
    type Item = &'a Selection;
    type IntoIter = std::slice::Iter<'a, Selection>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_keeps_click_order_and_removes_on_second_click() {
        let mut list = SelectionList::new();
        list.toggle(7);
        list.toggle(3);
        list.toggle(9);
        assert_eq!(
            list.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [7, 3, 9]
        );
        assert!(list.contains(3));

        list.toggle(3);
        assert_eq!(
            list.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [7, 9]
        );
        assert!(!list.contains(3));

        // Re-selecting appends, exactly like the builders did with their Vecs.
        list.toggle(3);
        assert_eq!(
            list.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [7, 9, 3]
        );
    }

    #[test]
    fn values_attach_to_the_selected_entry_and_clear_with_it() {
        let mut list = SelectionList::new();
        list.toggle(4);
        list.get_mut(4).expect("selected").value = Some(120);
        assert_eq!(list.value(4), Some(120));
        assert_eq!(list.value(5), None);

        list.remove(4);
        assert!(list.is_empty());
        assert_eq!(list.value(4), None);
    }

    #[test]
    fn clear_and_len_cover_the_whole_list() {
        let mut list = SelectionList::new();
        for id in [1, 2, 3] {
            list.toggle(id);
        }
        assert_eq!(list.len(), 3);
        list.clear();
        assert_eq!(list.len(), 0);
        assert!(list.is_empty());
    }
}
