//! Pure model of the tab strip. Actual pages (`WebView`s) live in the app and
//! are keyed by the `id` stored here.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    pub id: u64,
    /// Page title; empty when the page has not reported one yet.
    pub title: String,
    /// Current URL; empty for the built-in start page.
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct TabList {
    tabs: Vec<TabEntry>,
    /// Index into `tabs`; meaningless while `tabs` is empty.
    active: usize,
    next_id: u64,
}

impl TabList {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a tab at the end and makes it active. Returns its id.
    pub fn open(&mut self, title: impl Into<String>, url: impl Into<String>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(TabEntry {
            id,
            title: title.into(),
            url: url.into(),
        });
        self.active = self.tabs.len() - 1;
        id
    }

    /// Activates the tab at `index`. Returns false if there is no such tab.
    pub fn activate(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.active = index;
            true
        } else {
            false
        }
    }

    pub fn activate_id(&mut self, id: u64) -> bool {
        match self.index_of(id) {
            Some(index) => self.activate(index),
            None => false,
        }
    }

    /// Closes the tab at `index` and returns its id.
    /// If it was active, the right neighbour becomes active, or the left one
    /// when the closed tab was the last.
    pub fn close(&mut self, index: usize) -> Option<u64> {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active = 0;
        } else if index < self.active {
            self.active -= 1;
        } else if index == self.active && self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        Some(removed.id)
    }

    pub fn close_id(&mut self, id: u64) -> Option<u64> {
        let index = self.index_of(id)?;
        self.close(index)
    }

    pub fn close_active(&mut self) -> Option<u64> {
        let index = self.active_index()?;
        self.close(index)
    }

    /// Switches to the next tab, wrapping around. Returns its id.
    pub fn next(&mut self) -> Option<u64> {
        if self.tabs.is_empty() {
            return None;
        }
        self.active = (self.active + 1) % self.tabs.len();
        Some(self.tabs[self.active].id)
    }

    /// Switches to the previous tab, wrapping around. Returns its id.
    pub fn prev(&mut self) -> Option<u64> {
        if self.tabs.is_empty() {
            return None;
        }
        self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        Some(self.tabs[self.active].id)
    }

    /// `Ctrl+1`..`Ctrl+8` select the tab by number, `Ctrl+9` selects the last
    /// tab. Numbers without a tab do nothing and return None.
    pub fn select_shortcut(&mut self, number: usize) -> Option<u64> {
        if self.tabs.is_empty() {
            return None;
        }
        let index = match number {
            1..=8 => number - 1,
            9 => self.tabs.len() - 1,
            _ => return None,
        };
        if index < self.tabs.len() && self.activate(index) {
            Some(self.tabs[index].id)
        } else {
            None
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        if self.tabs.is_empty() {
            None
        } else {
            Some(self.active)
        }
    }

    pub fn active(&self) -> Option<&TabEntry> {
        self.tabs.get(self.active)
    }

    pub fn active_id(&self) -> Option<u64> {
        self.active().map(|tab| tab.id)
    }

    pub fn tabs(&self) -> &[TabEntry] {
        &self.tabs
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    pub fn get(&self, id: u64) -> Option<&TabEntry> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn set_title(&mut self, id: u64, title: impl Into<String>) -> bool {
        match self.tabs.iter_mut().find(|tab| tab.id == id) {
            Some(tab) => {
                tab.title = title.into();
                true
            },
            None => false,
        }
    }

    pub fn set_url(&mut self, id: u64, url: impl Into<String>) -> bool {
        match self.tabs.iter_mut().find(|tab| tab.id == id) {
            Some(tab) => {
                tab.url = url.into();
                true
            },
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &TabList) -> Vec<u64> {
        list.tabs().iter().map(|tab| tab.id).collect()
    }

    #[test]
    fn open_appends_and_activates() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "https://a.example/");
        let b = tabs.open("B", "https://b.example/");
        assert_ne!(a, b);
        assert_eq!(tabs.active().unwrap().title, "B");
        assert_eq!(tabs.active_index(), Some(1));
    }

    #[test]
    fn closing_active_tab_prefers_right_then_left() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        tabs.activate_id(b);
        assert_eq!(tabs.close_active(), Some(b));
        // Right neighbour C is now active.
        assert_eq!(tabs.active_id(), Some(c));
        // Close C (last): left neighbour A becomes active.
        assert_eq!(tabs.close_active(), Some(c));
        assert_eq!(tabs.active_id(), Some(a));
        assert_eq!(tabs.close_active(), Some(a));
        assert!(tabs.is_empty());
        assert_eq!(tabs.active_index(), None);
        assert_eq!(tabs.close_active(), None);
    }

    #[test]
    fn closing_other_tabs_keeps_active() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        tabs.activate_id(c);
        // Close a tab to the left: C stays active.
        assert_eq!(tabs.close(0), Some(a));
        assert_eq!(tabs.active_id(), Some(c));
        // Close a tab to the right of active: active stays.
        tabs.activate_id(b);
        let d = tabs.open("D", "");
        tabs.activate_id(b);
        assert_eq!(tabs.close_id(d), Some(d));
        assert_eq!(tabs.active_id(), Some(b));
        assert_eq!(ids(&tabs), vec![b, c]);
        assert_eq!(tabs.close(99), None);
        assert_eq!(tabs.close_id(999), None);
    }

    #[test]
    fn next_and_prev_wrap_around() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        assert_eq!(tabs.next(), Some(a));
        assert_eq!(tabs.next(), Some(b));
        assert_eq!(tabs.prev(), Some(a));
        assert_eq!(tabs.prev(), Some(c));
        assert_eq!(tabs.active_id(), Some(c));
    }

    #[test]
    fn ctrl_number_shortcuts() {
        let mut tabs = TabList::new();
        assert_eq!(tabs.select_shortcut(1), None);
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        assert_eq!(tabs.select_shortcut(1), Some(a));
        assert_eq!(tabs.select_shortcut(2), Some(b));
        // No fourth tab: nothing changes.
        assert_eq!(tabs.select_shortcut(4), None);
        assert_eq!(tabs.active_id(), Some(b));
        // Ctrl+3 selects the third tab, Ctrl+9 the last.
        assert_eq!(tabs.select_shortcut(3), Some(c));
        assert_eq!(tabs.select_shortcut(1), Some(a));
        assert_eq!(tabs.select_shortcut(9), Some(c));
        assert_eq!(tabs.select_shortcut(0), None);
    }

    #[test]
    fn ctrl9_selects_last_with_more_than_nine_tabs() {
        let mut tabs = TabList::new();
        let mut all = Vec::new();
        for i in 0..12 {
            all.push(tabs.open(format!("T{i}"), ""));
        }
        assert_eq!(tabs.select_shortcut(9), Some(all[11]));
        assert_eq!(tabs.select_shortcut(8), Some(all[7]));
        assert_eq!(tabs.select_shortcut(10), None);
    }

    #[test]
    fn title_and_url_updates_find_tab_by_id() {
        let mut tabs = TabList::new();
        let a = tabs.open("", "");
        assert!(tabs.set_title(a, "Title"));
        assert!(tabs.set_url(a, "https://example.com/"));
        assert!(!tabs.set_title(12345, "Nope"));
        assert_eq!(tabs.get(a).unwrap().title, "Title");
        assert_eq!(tabs.get(a).unwrap().url, "https://example.com/");
    }
}
