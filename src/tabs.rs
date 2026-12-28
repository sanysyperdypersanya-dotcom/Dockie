//! Pure model of the tab strip and its container folders. Actual pages
//! (`WebView`s) live in the app and are keyed by the `id` stored here.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub id: u64,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    pub id: u64,
    /// Page title; empty when the page has not reported one yet.
    pub title: String,
    /// Current URL; empty for the built-in start page.
    pub url: String,
    /// Folder that owns this tab.
    pub container_id: u64,
}

#[derive(Clone, Debug)]
pub struct TabList {
    /// Tabs in visual order: grouped by container, in container order.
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

    /// Removes a folder together with its tabs. The last folder is kept.
    pub fn remove_container(&mut self, id: u64) -> Option<Vec<u64>> {
        let index = self.container_index(id)?;
        if self.containers.len() <= 1 {
            return None;
        }
        let removed_ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| tab.container_id == id)
            .map(|tab| tab.id)
            .collect();
        let active_was_removed = self
            .active
            .is_some_and(|active| removed_ids.contains(&active));
        let active_position = self
            .active
            .and_then(|active| self.tabs.iter().position(|tab| tab.id == active));
        self.tabs.retain(|tab| tab.container_id != id);
        self.containers.remove(index);
        if active_was_removed {
            if self.tabs.is_empty() {
                self.active = None;
            } else {
                let position = active_position.unwrap_or(0).min(self.tabs.len() - 1);
                let next_id = self.tabs[position].id;
                let container_id = self.tabs[position].container_id;
                self.active = Some(next_id);
                if let Some(container) = self.container_mut(container_id) {
                    container.collapsed = false;
                }
            }
        }
        Some(removed_ids)
    }

    pub fn container_of(&self, tab_id: u64) -> Option<u64> {
        self.get(tab_id).map(|tab| tab.container_id)
    }

    pub fn tabs_in(&self, container_id: u64) -> impl Iterator<Item = &TabEntry> + '_ {
        self.tabs
            .iter()
            .filter(move |tab| tab.container_id == container_id)
    }

    /// Position just after the last tab of `container_id`.
    fn container_end_index(&self, container_id: u64) -> usize {
        let mut index = 0;
        for container in &self.containers {
            let count = self
                .tabs
                .iter()
                .filter(|tab| tab.container_id == container.id)
                .count();
            if container.id == container_id {
                return index + count;
            }
            index += count;
        }
        self.tabs.len()
    }

    /// Adds a tab at the end of the active folder and makes it active.
    pub fn open(&mut self, title: impl Into<String>, url: impl Into<String>) -> u64 {
        let container_id = match self.active_container_id() {
            Some(id) => id,
            None => self.ensure_default_container(),
        };
        self.open_in(container_id, title, url)
            .expect("active container exists")
    }

    /// Adds a tab to `container_id`, expands the folder and makes it active.
    pub fn open_in(
        &mut self,
        container_id: u64,
        title: impl Into<String>,
        url: impl Into<String>,
    ) -> Option<u64> {
        if self.container_index(container_id).is_none() {
            return None;
        }
        if let Some(container) = self.container_mut(container_id) {
            container.collapsed = false;
        }
        let id = self.next_id;
        self.next_id += 1;
        let index = self.container_end_index(container_id);
        self.tabs.insert(
            index,
            TabEntry {
                id,
                title: title.into(),
                url: url.into(),
                container_id,
            },
        );
        self.active = Some(id);
        Some(id)
    }

    pub fn move_tab(&mut self, tab_id: u64, target_container_id: u64) -> bool {
        self.move_tab_to(tab_id, target_container_id, usize::MAX)
    }

    /// Moves a tab to `target_container_id` at `index` (position among the
    /// target folder's tabs after the tab has been removed; clamped).
    pub fn move_tab_to(
        &mut self,
        tab_id: u64,
        target_container_id: u64,
        index: usize,
    ) -> bool {
        if self.container_index(target_container_id).is_none() {
            return false;
        }
        let Some(index_in_tabs) = self.index_of(tab_id) else {
            return false;
        };
        let mut tab = self.tabs.remove(index_in_tabs);
        tab.container_id = target_container_id;
        let target_tab_ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| tab.container_id == target_container_id)
            .map(|tab| tab.id)
            .collect();
        let index = index.min(target_tab_ids.len());
        let insert_at = if target_tab_ids.is_empty() {
            self.container_end_index(target_container_id)
        } else if index >= target_tab_ids.len() {
            self.index_of(target_tab_ids[target_tab_ids.len() - 1])
                .expect("target tab exists")
                + 1
        } else {
            self.index_of(target_tab_ids[index]).expect("target tab exists")
        };
        self.tabs.insert(insert_at, tab);
        if let Some(container) = self.container_mut(target_container_id) {
            container.collapsed = false;
        }
        true
    }

    /// Moves a folder to `target_index` among the folders under `Ship`
    /// (clamped) and re-groups the flat tab list accordingly.
    pub fn move_container(&mut self, container_id: u64, target_index: usize) -> bool {
        let Some(from) = self.container_index(container_id) else {
            return false;
        };
        let container = self.containers.remove(from);
        let to = target_index.min(self.containers.len());
        self.containers.insert(to, container);
        let mut reordered = Vec::with_capacity(self.tabs.len());
        for container in &self.containers {
            for tab in self
                .tabs
                .iter()
                .filter(|tab| tab.container_id == container.id)
            {
                reordered.push(tab.clone());
            }
        }
        self.tabs = reordered;
        true
    }

    /// Activates the tab at `index`. Returns false if there is no such tab.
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
        let container_id = self.tabs[index].container_id;
        self.active = Some(id);
        if let Some(container) = self.container_mut(container_id) {
            container.collapsed = false;
        }
        true
    }

    /// Closes the tab at `index` and returns its id.
    /// If it was active, the right neighbour becomes active, or the left one
    /// when the closed tab was the last.
    pub fn close(&mut self, index: usize) -> Option<u64> {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(index);
        if self.active == Some(removed.id) {
            if self.tabs.is_empty() {
                self.active = None;
            } else {
                let position = index.min(self.tabs.len() - 1);
                let next_id = self.tabs[position].id;
                let container_id = self.tabs[position].container_id;
                self.active = Some(next_id);
                if let Some(container) = self.container_mut(container_id) {
                    container.collapsed = false;
                }
            }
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

    /// Tabs in shortcut order: expanded folders' tabs plus the active tab
    /// even when its folder is collapsed.
    fn visible_tab_ids(&self) -> Vec<u64> {
        let mut ids = Vec::new();
        for container in &self.containers {
            if container.collapsed {
                if let Some(active) = self.active {
                    if self
                        .tabs
                        .iter()
                        .any(|tab| tab.id == active && tab.container_id == container.id)
                    {
                        ids.push(active);
                    }
                }
            } else {
                ids.extend(
                    self.tabs
                        .iter()
                        .filter(|tab| tab.container_id == container.id)
                        .map(|tab| tab.id),
                );
            }
        }
        ids
    }

    /// Switches to the next tab, wrapping around. Returns its id.
    pub fn next(&mut self) -> Option<u64> {
        let order = self.visible_tab_ids();
        if order.is_empty() {
            return None;
        }
        let position = self
            .active
            .and_then(|active| order.iter().position(|id| *id == active));
        let next_position = match position {
            Some(position) => (position + 1) % order.len(),
            None => 0,
        };
        let next_id = order[next_position];
        self.activate_id(next_id);
        Some(next_id)
    }

    /// Switches to the previous tab, wrapping around. Returns its id.
    pub fn prev(&mut self) -> Option<u64> {
        let order = self.visible_tab_ids();
        if order.is_empty() {
            return None;
        }
        let position = self
            .active
            .and_then(|active| order.iter().position(|id| *id == active));
        let prev_position = match position {
            Some(position) => (position + order.len() - 1) % order.len(),
            None => order.len() - 1,
        };
        let prev_id = order[prev_position];
        self.activate_id(prev_id);
        Some(prev_id)
    }

    /// `Ctrl+1`..`Ctrl+8` select the tab by number, `Ctrl+9` selects the last
    /// tab. Numbers without a tab do nothing and return None.
    pub fn select_shortcut(&mut self, number: usize) -> Option<u64> {
        let order = self.visible_tab_ids();
        let index = match number {
            1..=8 => number - 1,
            9 => order.len().checked_sub(1)?,
            _ => return None,
        };
        let id = *order.get(index)?;
        if self.activate_id(id) {
            Some(id)
        } else {
            None
        }
    }

    pub fn active_container_id(&self) -> Option<u64> {
        if let Some(tab) = self.active() {
            Some(tab.container_id)
        } else {
            self.containers.first().map(|container| container.id)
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

    #[test]
    fn new_list_has_no_containers_and_open_creates_default() {
        let mut tabs = TabList::new();
        assert!(tabs.containers().is_empty());
        let id = tabs.open("A", "");
        assert_eq!(tabs.containers().len(), 1);
        assert_eq!(tabs.containers()[0].name, "container 1");
        assert_eq!(tabs.container_of(id), Some(tabs.containers()[0].id));
    }

    #[test]
    fn new_containers_get_numbered_default_names() {
        let mut tabs = TabList::new();
        let first = tabs.open("A", "");
        let first_id = tabs.container_of(first).unwrap();
        assert_eq!(tabs.container(first_id).unwrap().name, "container 1");
        let second_name = tabs.next_container_name();
        assert_eq!(second_name, "container 2");
        let second = tabs.create_container(second_name);
        assert_eq!(tabs.container(second).unwrap().name, "container 2");
        assert!(tabs.rename_container(second, "Робота"));
        let third_name = tabs.next_container_name();
        assert_eq!(third_name, "container 3");
        assert!(tabs.rename_container(first_id, "Читання"));
        assert_eq!(tabs.next_container_name(), "container 3");
    }

    #[test]
    fn open_in_puts_tab_in_container_and_expands_it() {
        let mut tabs = TabList::new();
        let work = tabs.create_container("Робота");
        let reading = tabs.create_container("Читання");
        let b = tabs.open_in(work, "B", "").unwrap();
        assert_eq!(tabs.container_of(b), Some(work));
        tabs.activate_id(b);
        tabs.set_container_collapsed(reading, true);
        let a = tabs.open_in(reading, "A", "").unwrap();
        assert_eq!(tabs.container_of(a), Some(reading));
        assert!(!tabs.container(reading).unwrap().collapsed);
        let c = tabs.open("C", "");
        assert_eq!(tabs.container_of(c), Some(reading));
    }

    #[test]
    fn move_tab_keeps_active_and_moves_to_end_of_target() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        let other = tabs.create_container("Інша");
        assert!(tabs.move_tab(b, other));
        assert_eq!(ids(&tabs), vec![a, c, b]);
        assert_eq!(tabs.container_of(b), Some(other));
        assert_eq!(tabs.active_id(), Some(c));
        assert!(!tabs.move_tab(999, other));
    }

    #[test]
    fn activate_expands_collapsed_container() {
        let mut tabs = TabList::new();
        let other = tabs.create_container("Інша");
        let hidden = tabs.open_in(other, "H", "").unwrap();
        tabs.set_container_collapsed(other, true);
        assert!(tabs.activate_id(hidden));
        assert!(!tabs.container(other).unwrap().collapsed);
        assert_eq!(tabs.active_id(), Some(hidden));
        assert_eq!(tabs.active_container_id(), Some(other));
    }

    #[test]
    fn remove_container_closes_its_tabs_and_activates_neighbour() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let second = tabs.create_container("Друга");
        let b = tabs.open_in(second, "B", "").unwrap();
        tabs.activate_id(a);
        let c = tabs.open("C", "");
        assert_eq!(tabs.container_of(c), Some(tabs.container_of(a).unwrap()));
        tabs.activate_id(b);
        let removed = tabs.remove_container(second).unwrap();
        assert_eq!(removed, vec![b]);
        assert_eq!(tabs.container_of(b), None);
        assert_eq!(tabs.active_id(), Some(c));
        assert!(tabs.remove_container(tabs.containers()[0].id).is_none());
    }

    #[test]
    fn shortcuts_follow_visible_order() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let closed = tabs.create_container("Згорнута");
        let hidden = tabs.open_in(closed, "H", "").unwrap();
        tabs.activate_id(a);
        let b = tabs.open("B", "");
        tabs.set_container_collapsed(closed, true);
        tabs.activate_id(a);
        assert_eq!(tabs.next(), Some(b));
        assert_eq!(tabs.next(), Some(a));
        assert_eq!(tabs.select_shortcut(2), Some(b));
        assert_eq!(tabs.select_shortcut(9), Some(b));
        let _ = hidden;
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
    fn move_tab_to_inserts_at_position_and_reorders() {
        let mut tabs = TabList::new();
        let a = tabs.open("A", "");
        let b = tabs.open("B", "");
        let c = tabs.open("C", "");
        let default = tabs.container_of(a).unwrap();
        assert!(tabs.move_tab_to(c, default, 1));
        assert_eq!(ids(&tabs), vec![a, c, b]);
        assert_eq!(tabs.active_id(), Some(c));
        let other = tabs.create_container("Інша");
        assert!(tabs.move_tab_to(a, other, 0));
        assert_eq!(tabs.container_of(a), Some(other));
        assert_eq!(ids(&tabs), vec![c, b, a]);
        // Clamped append into an empty folder.
        assert!(tabs.move_tab_to(b, other, 99));
        assert_eq!(ids(&tabs), vec![c, a, b]);
        assert!(!tabs.move_tab_to(999, other, 0));
    }

    #[test]
    fn move_container_reorders_folders_and_flat_tabs() {
        let mut tabs = TabList::new();
        let first = tabs.create_container("Перша");
        let second = tabs.create_container("Друга");
        let a = tabs.open_in(first, "A", "").unwrap();
        let b = tabs.open_in(second, "B", "").unwrap();
        let c = tabs.open_in(second, "C", "").unwrap();
        assert!(tabs.move_container(second, 0));
        let names: Vec<&str> = tabs.containers().iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Друга", "Перша"]);
        assert_eq!(ids(&tabs), vec![b, c, a]);
        assert_eq!(tabs.active_id(), Some(c));
        assert!(tabs.move_container(first, 99));
        let names: Vec<&str> = tabs.containers().iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Друга", "Перша"]);
        assert!(!tabs.move_container(999, 0));
    }
}
