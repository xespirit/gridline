use std::collections::BTreeSet;

use crossterm::event::KeyModifiers;

use super::{Entry, Panel};

impl Panel {
    pub fn is_selected(&self, index: usize) -> bool {
        let Some(entry) = self.entries.get(index) else {
            return false;
        };

        match &self.selected_paths {
            Some(paths) => !entry.parent && paths.contains(&entry.path),
            None => self.selection.selected() == Some(index),
        }
    }

    pub fn selected_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| !entry.parent && self.is_selected(*index))
            .map(|(_, entry)| entry)
    }

    pub fn selection_count(&self) -> usize {
        self.selected_entries().count()
    }

    pub fn selection_visible(&self, active: bool) -> bool {
        active || self.selected_paths.is_some()
    }

    pub fn select_index(&mut self, index: Option<usize>, modifiers: KeyModifiers) {
        if self.loading {
            return;
        }

        let index = index.filter(|index| *index < self.entries.len());
        let offset = self.selection.offset();
        let previous = self
            .selection
            .selected()
            .filter(|index| *index < self.entries.len());

        let control = modifiers.contains(KeyModifiers::CONTROL);
        let shift = modifiers.contains(KeyModifiers::SHIFT);

        if let Some(index) = index {
            if shift {
                let anchor = self
                    .selection_anchor
                    .as_ref()
                    .and_then(|path| self.entries.iter().position(|entry| &entry.path == path))
                    .or(previous)
                    .unwrap_or(index);

                let mut paths = if control {
                    self.selected_entries()
                        .map(|entry| entry.path.clone())
                        .collect()
                } else {
                    BTreeSet::new()
                };

                paths.extend(
                    self.entries[anchor.min(index)..=anchor.max(index)]
                        .iter()
                        .filter(|entry| !entry.parent)
                        .map(|entry| entry.path.clone()),
                );
                self.selected_paths = Some(paths);
                self.selection_anchor = Some(self.entries[anchor].path.clone());
            } else if control {
                let mut paths: BTreeSet<_> = self
                    .selected_entries()
                    .map(|entry| entry.path.clone())
                    .collect();
                let entry = &self.entries[index];

                if !entry.parent && !paths.remove(&entry.path) {
                    paths.insert(entry.path.clone());
                }

                self.selected_paths = Some(paths);
                self.selection_anchor = Some(entry.path.clone());
            } else {
                self.selected_paths = None;
                self.selection_anchor = Some(self.entries[index].path.clone());
            }

            self.manual_scroll = false;
        } else {
            self.selected_paths = None;
            self.selection_anchor = None;
        }

        self.selection.select(index);

        if index.is_none() {
            *self.selection.offset_mut() = offset;
        }
    }

    pub fn select_all(&mut self) {
        if self.loading {
            return;
        }

        self.selected_paths = Some(
            self.entries
                .iter()
                .filter(|entry| !entry.parent)
                .map(|entry| entry.path.clone())
                .collect(),
        );

        if self.selected().is_none_or(|entry| entry.parent) {
            self.selection
                .select(self.entries.iter().position(|entry| !entry.parent));
        }

        self.selection_anchor = self.selected().map(|entry| entry.path.clone());
    }

    pub(super) fn restore_selection(&mut self, same_path: bool, created: bool) {
        if !same_path || created {
            self.selected_paths = None;
            self.selection_anchor = None;
        } else {
            let visible: BTreeSet<_> = self.entries.iter().map(|entry| &entry.path).collect();

            if let Some(paths) = &mut self.selected_paths {
                paths.retain(|path| visible.contains(path));
            }

            if self
                .selection_anchor
                .as_ref()
                .is_some_and(|path| !visible.contains(path))
            {
                self.selection_anchor = None;
            }
        }
    }
}
