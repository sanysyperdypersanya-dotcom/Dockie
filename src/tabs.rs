//! Pure model of the top tab strip and the container shelves. Open tabs live
//! in the strip; stored tabs live in container folders. Actual pages
//! (`WebView`s) live in the app and exist only for open tabs.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredTab {
    pub id: u64,
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub id: u64,
    pub name: String,
    pub collapsed: bool,
    pub tabs: Vec<StoredTab>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    pub id: u64,
    /// Page title; empty when the page has not reported one yet.
    pub title: String,
    /// Current URL; empty for the built-in start page.
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct TabList {
    /// Open tabs in top strip order.
    tabs: Vec<TabEntry>,
    containers: Vec<Container>,
    active: Option<u64>,
    next_id: u64,
    next_container_id: u64,
}

impl Default for TabList {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            containers: Vec::new(),
            active: None,
            next_id: 0,
            next_container_id: 1,
        }
    }
}

impl TabList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn containers(&self) -> &[Container] {
        &self.containers
    }

    pub fn container(&self, id: u64) -> Option<&Container> {
        self.containers.iter().find(|container| container.id == id)
    }

    fn container_index(&self, id: u64) -> Option<usize> {
        self.containers.iter().position(|container| container.id == id)
    }

    fn container_mut(&mut self, id: u64) -> Option<&mut Container> {
        self.containers.iter_mut().find(|container| container.id == id)
    }

    pub fn create_container(&mut self, name: impl Into<String>) -> u64 {
        let id = self.next_container_id;
        self.next_container_id += 1;
        self.containers.push(Container {
            id,
            name: name.into(),
            collapsed: false,
            tabs: Vec::new(),
        });
        id
    }

    pub fn ensure_default_container(&mut self) -> u64 {
        match self.containers.first() {
            Some(container) => container.id,
            None => self.create_container("container 1"),
        }
    }

    /// Next unused default folder name ("container 1", "container 2", ...).
    pub fn next_container_name(&self) -> String {
        let max_suffix = self
            .containers
            .iter()
            .filter_map(|container| {
                container
                    .name
                    .strip_prefix("container ")
                    .and_then(|suffix| suffix.parse::<u64>().ok())
            })
            .max()
            .unwrap_or(0);
        let next = (self.containers.len() as u64 + 1).max(max_suffix + 1);
        format!("container {next}")
    }

    pub fn rename_container(&mut self, id: u64, name: impl Into<String>) -> bool {
        let name = name.into();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        match self.container_mut(id) {
            Some(container) => {
                container.name = trimmed.to_string();
                true
            },
            None => false,
        }
    }

    pub fn set_container_collapsed(&mut self, id: u64, collapsed: bool) -> bool {
        match self.container_mut(id) {
            Some(container) => {
                container.collapsed = collapsed;
                true
            },
            None => false,
        }
    }

    pub fn toggle_container(&mut self, id: u64) -> Option<bool> {
        let container = self.container_mut(id)?;
        container.collapsed = !container.collapsed;
        Some(container.collapsed)
    }

    /// Removes a shelf together with its stored tabs. The last shelf is kept.
    /// Open tabs and the active tab are unaffected.
    pub fn remove_container(&mut self, id: u64) -> Option<Vec<u64>> {
        let index = self.container_index(id)?;
        if self.containers.len() <= 1 {
            return None;
        }
        let container = self.containers.remove(index);
        Some(container.tabs.into_iter().map(|tab| tab.id).collect())
    }

    /// Container that owns the stored tab `tab_id`, if any.
    pub fn container_of(&self, tab_id: u64) -> Option<u64> {
        self.stored_location(tab_id).map(|(container_id, _)| container_id)
    }

    pub fn stored_in(&self, container_id: u64) -> &[StoredTab] {
        self.container(container_id)
            .map(|container| container.tabs.as_slice())
            .unwrap_or(&[])
    }

    pub fn stored_location(&self, stored_id: u64) -> Option<(u64, usize)> {
        for container in &self.containers {
            if let Some(index) = container.tabs.iter().position(|tab| tab.id == stored_id) {
                return Some((container.id, index));
            }
        }
        None
    }

    pub fn stored_tab(&self, stored_id: u64) -> Option<&StoredTab> {
        let (container_id, index) = self.stored_location(stored_id)?;
        self.container(container_id)
            .and_then(|container| container.tabs.get(index))
    }

    /// Appends a stored tab to a container shelf without touching open tabs.
    pub fn add_stored(
        &mut self,
        container_id: u64,
        title: impl Into<String>,
        url: impl Into<String>,
    ) -> Option<u64> {
        if self.container_index(container_id).is_none() {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let container = self.container_mut(container_id)?;
        container.tabs.push(StoredTab {
            id,
            title: title.into(),
            url: url.into(),
        });
        Some(id)
    }

    /// Adds an open tab at `index` (clamped) and makes it active.
    pub fn open_at(
        &mut self,
        index: usize,
        title: impl Into<String>,
        url: impl Into<String>,
    ) -> u64 {
        if self.containers.is_empty() {
            self.ensure_default_container();
        }
        let id = self.next_id;
        self.next_id += 1;
        let index = index.min(self.tabs.len());
        self.tabs.insert(
            index,
            TabEntry {
                id,
                title: title.into(),
                url: url.into(),
            },
        );
        self.active = Some(id);
        id
    }

    /// Adds a tab at the end of the top strip and makes it active.
    pub fn open(&mut self, title: impl Into<String>, url: impl Into<String>) -> u64 {
        self.open_at(usize::MAX, title, url)
    }

    /// Moves an open tab to `index` (clamped, after removal); active stays.
    pub fn move_open_tab(&mut self, tab_id: u64, index: usize) -> bool {
        let Some(position) = self.index_of(tab_id) else {
            return false;
        };
        let tab = self.tabs.remove(position);
        let index = index.min(self.tabs.len());
        self.tabs.insert(index, tab);
        true
    }

    /// Moves an open tab into a container shelf, closing it from the strip.
    /// If it was active, the right neighbour becomes active, else the left,
    /// else there is no active tab.
    pub fn store_tab(&mut self, tab_id: u64, container_id: u64, index: usize) -> bool {
        if self.container_index(container_id).is_none() {
            return false;
        }
        let Some(position) = self.index_of(tab_id) else {
            return false;
        };
        let tab = self.tabs.remove(position);
        if self.active == Some(tab.id) {
            self.active = if self.tabs.is_empty() {
                None
            } else {
                Some(self.tabs[position.min(self.tabs.len() - 1)].id)
            };
        }
        let Some(container) = self.container_mut(container_id) else {
            return false;
        };
        let target_index = index.min(container.tabs.len());
        container.tabs.insert(
            target_index,
            StoredTab {
                id: tab.id,
                title: tab.title,
                url: tab.url,
            },
        );
        container.collapsed = false;
        true
    }

    /// Opens a stored tab at `open_index` in the strip, keeping its id and
    /// making it active. Returns false when the stored tab does not exist.
    pub fn open_stored(&mut self, stored_id: u64, open_index: usize) -> bool {
        let Some((container_id, position)) = self.stored_location(stored_id) else {
            return false;
        };
        let Some(container) = self.container_mut(container_id) else {
            return false;
        };
        let stored = container.tabs.remove(position);
        let open_index = open_index.min(self.tabs.len());
        self.tabs.insert(
            open_index,
            TabEntry {
                id: stored.id,
                title: stored.title,
                url: stored.url,
            },
        );
        self.active = Some(stored.id);
        true
    }

    /// Moves a stored tab to `target_container_id` at `index` (clamped),
    /// expanding the target shelf.
    pub fn move_stored_tab(&mut self, stored_id: u64, target_container_id: u64, index: usize) -> bool {
        if self.container_index(target_container_id).is_none() {
            return false;
        }
        let Some((source_container_id, position)) = self.stored_location(stored_id) else {
            return false;
        };
        let Some(source) = self.container_mut(source_container_id) else {
            return false;
        };
        let stored = source.tabs.remove(position);
        let Some(target) = self.container_mut(target_container_id) else {
            return false;
        };
        let index = index.min(target.tabs.len());
        target.tabs.insert(index, stored);
        target.collapsed = false;
        true
    }

    pub fn delete_stored(&mut self, stored_id: u64) -> bool {
        let Some((container_id, position)) = self.stored_location(stored_id) else {
            return false;
        };
        let Some(container) = self.container_mut(container_id) else {
            return false;
        };
        container.tabs.remove(position);
        true
    }

    /// Moves a folder to `target_index` among the folders under Ship.
    pub fn move_container(&mut self, container_id: u64, target_index: usize) -> bool {
        let Some(from) = self.container_index(container_id) else {
            return false;
        };
        let container = self.containers.remove(from);
        let to = target_index.min(self.containers.len());
        self.containers.insert(to, container);
        true
    }

    /// Activates the open tab at `index`. Returns false if there is no such tab.
    pub fn activate(&mut self, index: usize) -> bool {
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        let id = tab.id;
        self.activate_id(id)
    }

    pub fn activate_id(&mut self, id: u64) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        self.active = Some(self.tabs[index].id);
        true
    }

    /// Closes the open tab at `index` and returns its id.
    /// If it was active, the right neighbour becomes active, or the left one
    /// when the closed tab was the last.
    pub fn close(&mut self, index: usize) -> Option<u64> {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(index);
        if self.active == Some(removed.id) {
            self.active = if self.tabs.is_empty() {
                None
            } else {
                let position = index.min(self.tabs.len() - 1);
                Some(self.tabs[position].id)
            };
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
        let position = self
            .active
            .and_then(|active| self.index_of(active));
        let next_position = match position {
            Some(position) => (position + 1) % self.tabs.len(),
            None => 0,
        };
        let next_id = self.tabs[next_position].id;
        self.activate_id(next_id);
        Some(next_id)
    }

    /// Switches to the previous tab, wrapping around. Returns its id.
    pub fn prev(&mut self) -> Option<u64> {
        if self.tabs.is_empty() {
            return None;
        }
        let position = self
            .active
            .and_then(|active| self.index_of(active));
        let prev_position = match position {
            Some(position) => (position + self.tabs.len() - 1) % self.tabs.len(),
            None => self.tabs.len() - 1,
        };
        let prev_id = self.tabs[prev_position].id;
        self.activate_id(prev_id);
        Some(prev_id)
    }

    /// `Ctrl+1`..`Ctrl+8` select the tab by number, `Ctrl+9` selects the last
    /// tab. Numbers without a tab do nothing and return None.
    pub fn select_shortcut(&mut self, number: usize) -> Option<u64> {
        let index = match number {
            1..=8 => number - 1,
            9 => self.tabs.len().checked_sub(1)?,
            _ => return None,
        };
        let id = self.tabs.get(index)?.id;
        if self.activate_id(id) {
            Some(id)
        } else {
            None
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        let active = self.active?;
        self.index_of(active)
    }

    pub fn active(&self) -> Option<&TabEntry> {
        let active = self.active?;
        self.get(active)
    }

    pub fn active_id(&self) -> Option<u64> {
        self.active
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

    fn stored_ids(list: &TabList, container_id: u64) -> Vec<u64> {
        list.stored_in(container_id)
            .iter()
            .map(|tab| tab.id)
            .collect()
    }

    #[test]
    fn open_tabs_are_only_in_top_strip_and_open_creates_default_container() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "https://a/");
        let b = tabs.open("B", "https://b/");
        assert_eq!(tabs.containers().len(), 1);
        assert_eq!(tabs.containers()[0].name, "container 1");
        assert!(tabs.containers()[0].tabs.is_empty());
        assert_eq!(ids(&tabs), vec![a, b]);
        assert_eq!(tabs.active_id(), Some(b));
        assert_eq!(tabs.container_of(b), None);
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
    fn open_at_inserts_at_clamped_position_and_activates() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open_at(0, "C", "");
        assert_eq!(ids(&tabs), vec![c, a, b]);
        assert_eq!(tabs.active_id(), Some(c));
        let d = tabs.open_at(99, "D", "");
        assert_eq!(ids(&tabs), vec![c, a, b, d]);
    }

    #[test]
    fn closing_active_tab_prefers_right_then_left() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        tabs.activate_id(b);
        assert_eq!(tabs.close_active(), Some(b));
        assert_eq!(tabs.active_id(), Some(c));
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
        assert_eq!(tabs.close(0), Some(a));
        assert_eq!(tabs.active_id(), Some(c));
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
        assert_eq!(tabs.select_shortcut(4), None);
        assert_eq!(tabs.active_id(), Some(b));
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

    #[test]
    fn store_tab_moves_open_tab_to_container_and_updates_active() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "https://a/");
        let b = tabs.open("B", "https://b/");
        let c = tabs.open("C", "https://c/");
        let shelf = tabs.create_container("Полиця");
        assert!(tabs.store_tab(c, shelf, usize::MAX));
        assert_eq!(ids(&tabs), vec![a, b]);
        assert_eq!(tabs.active_id(), Some(b));
        let stored = tabs.stored_tab(c).unwrap();
        assert_eq!(
            (stored.title.as_str(), stored.url.as_str()),
            ("C", "https://c/")
        );
        assert!(!tabs.container(shelf).unwrap().collapsed);
        assert!(tabs.store_tab(b, shelf, 0));
        assert_eq!(stored_ids(&tabs, shelf), vec![b, c]);
        assert_eq!(tabs.active_id(), Some(a));
        assert!(tabs.store_tab(a, shelf, usize::MAX));
        assert_eq!(tabs.active_id(), None);
        assert!(tabs.is_empty());
        assert_eq!(stored_ids(&tabs, shelf), vec![b, c, a]);
        assert!(!tabs.store_tab(999, shelf, 0));
        assert!(!tabs.store_tab(shelf, 999, 0));
    }

    #[test]
    fn storing_active_middle_tab_prefers_right_then_left() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        let shelf = tabs.create_container("Полиця");
        tabs.activate_id(b);
        assert!(tabs.store_tab(b, shelf, 0));
        assert_eq!(tabs.active_id(), Some(c));
        tabs.activate_id(a);
        assert!(tabs.store_tab(a, shelf, 0));
        assert_eq!(tabs.active_id(), Some(c));
        tabs.activate_id(c);
        assert!(tabs.store_tab(c, shelf, 0));
        assert_eq!(tabs.active_id(), None);
    }

    #[test]
    fn store_tab_expands_collapsed_container() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let shelf = tabs.create_container("Полиця");
        tabs.set_container_collapsed(shelf, true);
        assert!(tabs.store_tab(a, shelf, 0));
        assert!(!tabs.container(shelf).unwrap().collapsed);
    }

    #[test]
    fn open_stored_inserts_at_index_activates_and_keeps_id() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "https://a/");
        let b = tabs.open("B", "https://b/");
        let shelf = tabs.create_container("Полиця");
        assert!(tabs.store_tab(a, shelf, usize::MAX));
        assert_eq!(tabs.active_id(), Some(b));
        assert!(tabs.open_stored(a, 0));
        assert!(tabs.stored_tab(a).is_none());
        assert_eq!(ids(&tabs), vec![a, b]);
        assert_eq!(tabs.active_id(), Some(a));
        assert!(!tabs.open_stored(a, 0));
        assert!(!tabs.open_stored(999, 0));
        assert_eq!(ids(&tabs), vec![a, b]);
    }

    #[test]
    fn stored_tabs_reorder_move_between_containers_and_delete() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        let one = tabs.create_container("Одна");
        let two = tabs.create_container("Друга");
        tabs.store_tab(a, one, 0);
        tabs.store_tab(b, one, 0);
        tabs.store_tab(c, two, 0);
        assert_eq!(tabs.stored_location(a), Some((one, 1)));
        assert_eq!(tabs.stored_location(c), Some((two, 0)));
        assert!(tabs.move_stored_tab(b, one, 1));
        assert_eq!(stored_ids(&tabs, one), vec![a, b]);
        assert!(tabs.move_stored_tab(b, two, 0));
        assert_eq!(stored_ids(&tabs, one), vec![a]);
        assert_eq!(stored_ids(&tabs, two), vec![b, c]);
        assert!(tabs.delete_stored(b));
        assert!(tabs.stored_tab(b).is_none());
        assert!(!tabs.delete_stored(b));
        assert!(!tabs.move_stored_tab(999, two, 0));
        assert!(!tabs.move_stored_tab(a, 999, 0));
        assert!(tabs.stored_in(999).is_empty());
    }

    #[test]
    fn add_stored_appends_without_changing_open_tabs_or_active() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let shelf = tabs.create_container("Полиця");
        let stored = tabs.add_stored(shelf, "Saved", "https://saved/").unwrap();
        assert_eq!(tabs.stored_tab(stored).unwrap().title, "Saved");
        assert_eq!(tabs.active_id(), Some(a));
        assert_eq!(tabs.stored_location(stored), Some((shelf, 0)));
        assert!(tabs.add_stored(999, "X", "https://x/").is_none());
    }

    #[test]
    fn move_open_tab_reorders_without_changing_active_or_containers() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        assert!(tabs.move_open_tab(c, 0));
        assert_eq!(ids(&tabs), vec![c, a, b]);
        assert_eq!(tabs.active_id(), Some(c));
        assert!(tabs.move_open_tab(a, 99));
        assert_eq!(ids(&tabs), vec![c, b, a]);
        assert!(!tabs.move_open_tab(999, 0));
    }

    #[test]
    fn new_containers_get_numbered_default_names() {
        let mut tabs = TabList::new();
        tabs.open("A", "");
        let first_id = tabs.containers()[0].id;
        assert_eq!(tabs.container(first_id).unwrap().name, "container 1");
        assert_eq!(tabs.next_container_name(), "container 2");
        let second = tabs.create_container(tabs.next_container_name());
        assert_eq!(tabs.container(second).unwrap().name, "container 2");
        assert!(tabs.rename_container(second, "Робота"));
        assert_eq!(tabs.next_container_name(), "container 3");
        assert!(tabs.rename_container(first_id, "Читання"));
        assert_eq!(tabs.next_container_name(), "container 3");
    }

    #[test]
    fn rename_and_toggle_container() {
        let mut tabs = TabList::new();
        let id = tabs.create_container("Стара");
        assert!(tabs.rename_container(id, "Нова"));
        assert!(!tabs.rename_container(id, "   "));
        assert!(!tabs.rename_container(999, "X"));
        assert_eq!(tabs.container(id).unwrap().name, "Нова");
        assert_eq!(tabs.toggle_container(id), Some(true));
        assert_eq!(tabs.toggle_container(id), Some(false));
    }

    #[test]
    fn remove_container_deletes_only_its_stored_tabs() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let one = tabs.containers()[0].id;
        let two = tabs.create_container("Друга");
        let b = tabs.open("B", "");
        tabs.store_tab(b, two, 0);
        let removed = tabs.remove_container(two).unwrap();
        assert_eq!(removed, vec![b]);
        assert_eq!(tabs.active_id(), Some(a));
        assert!(tabs.container(two).is_none());
        assert!(tabs.remove_container(one).is_none());
    }

    #[test]
    fn move_container_reorders_folders_and_keeps_stored_tabs() {
        let mut tabs = TabList::new();
        let first = tabs.create_container("Перша");
        let second = tabs.create_container("Друга");
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        tabs.store_tab(a, first, 0);
        tabs.store_tab(b, second, 0);
        assert!(tabs.move_container(second, 0));
        let names: Vec<&str> = tabs.containers().iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Друга", "Перша"]);
        assert_eq!(stored_ids(&tabs, second), vec![b]);
        assert_eq!(stored_ids(&tabs, first), vec![a]);
        assert!(!tabs.move_container(999, 0));
    }
}
