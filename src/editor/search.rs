use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui_textarea::{CursorMove, TextArea};

use super::{Editor, MAX_FILE};

#[derive(Default)]
pub struct Search {
    pub visible: bool,
    pub replacing: bool,
    pub replacement_focused: bool,
    pub query: TextArea<'static>,
    pub replacement: TextArea<'static>,
    pub status: String,
    last_query: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchAction {
    Next,
    Previous,
    ReplaceOne,
    ReplaceAll,
    Close,
}

impl Search {
    pub fn field_mut(&mut self) -> &mut TextArea<'static> {
        if self.replacement_focused {
            &mut self.replacement
        } else {
            &mut self.query
        }
    }

    pub(super) fn paste(&mut self, text: &str) {
        let value: String = text
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        self.field_mut().insert_str(value);
    }
}

impl Editor {
    pub fn open_search(&mut self, replacing: bool) {
        if self.loading || self.read_only() {
            return;
        }

        self.search.visible = true;
        self.search.replacing = replacing;
        self.search.replacement_focused = false;
        self.search.last_query.clear();
        self.search.status = if replacing {
            "Tab: switch field · Alt+R: replace · Alt+A: all · Esc: close"
        } else {
            "Enter/F3: next · Shift+F3: previous · Esc: close · Case-sensitive"
        }
        .into();
        self.search.query.select_all();
    }

    /// Search fields capture typing before document shortcuts and editing.
    pub fn search_key(&mut self, key: KeyEvent) -> bool {
        if !self.search.visible {
            return false;
        }

        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let code = match key.code {
            KeyCode::Char(character) => KeyCode::Char(character.to_ascii_lowercase()),
            code => code,
        };
        let action = match code {
            KeyCode::Esc => Some(SearchAction::Close),
            KeyCode::F(3) => Some(if shift {
                SearchAction::Previous
            } else {
                SearchAction::Next
            }),
            KeyCode::Enter if shift => Some(SearchAction::Previous),
            KeyCode::Enter if self.search.replacement_focused => Some(SearchAction::ReplaceOne),
            KeyCode::Enter => Some(SearchAction::Next),
            KeyCode::Char('r') if alt => Some(SearchAction::ReplaceOne),
            KeyCode::Char('a') if alt => Some(SearchAction::ReplaceAll),
            KeyCode::Char('a') if control => {
                self.search.field_mut().select_all();

                return true;
            }

            KeyCode::Char('u') if control => {
                let field = self.search.field_mut();
                field.select_all();
                field.delete_str(0);

                return true;
            }

            KeyCode::Tab | KeyCode::BackTab => {
                if self.search.replacing {
                    self.search.replacement_focused = !self.search.replacement_focused;
                }

                return true;
            }

            KeyCode::Char('f' | 'h' | 's' | 'o' | 'n') if control => return false,
            _ if alt => return false,
            _ => None,
        };

        let field_key = match code {
            KeyCode::Char(character) if control => "cxvzykw".contains(character),
            KeyCode::Char(_)
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::Backspace
            | KeyCode::Delete => true,
            _ => false,
        };

        if let Some(action) = action {
            self.search_action(action);
        } else if field_key {
            self.search.field_mut().input(key);
        }

        true
    }

    pub fn search_action(&mut self, action: SearchAction) {
        if self.loading || self.read_only() {
            return;
        }

        match action {
            SearchAction::Close => {
                self.search.visible = false;
                let _ = self.text.set_search_pattern("");
            }

            SearchAction::Next => self.find_match(false),
            SearchAction::Previous => self.find_match(true),
            SearchAction::ReplaceOne if self.search.replacing => self.replace_match(),
            SearchAction::ReplaceAll if self.search.replacing => self.replace_all(),
            _ => {}
        }
    }

    fn prepare_search(&mut self) -> bool {
        let query = &self.search.query.lines()[0];

        if query.is_empty() {
            self.text.cancel_selection();
            self.search.last_query.clear();
            let _ = self.text.set_search_pattern("");
            self.search.status = "Enter text to find".into();

            return false;
        }

        // The widget uses regex internally; every user metacharacter stays literal.
        let mut pattern = String::new();

        for character in query.chars() {
            if "\\.+*?()|[]{}^$".contains(character) {
                pattern.push('\\');
            }

            pattern.push(character);
        }

        if let Err(error) = self.text.set_search_pattern(pattern) {
            self.search.status = format!("Cannot search: {error}");

            return false;
        }

        true
    }

    fn find_match(&mut self, backwards: bool) {
        if !self.prepare_search() {
            return;
        }

        let include_current = self.search.last_query != self.search.query.lines()[0];
        self.search
            .last_query
            .clone_from(&self.search.query.lines()[0]);
        let before = self.text.cursor();
        let skip_selection = !backwards
            && !include_current
            && self.text.selection_range().is_some_and(|(start, end)| {
                before == start
                    && start.0 == end.0
                    && end.1 - start.1 == self.search.query.lines()[0].chars().count()
            });
        self.text.cancel_selection();

        if skip_selection {
            self.advance_match();
        }

        let found = if backwards {
            self.text.search_back(include_current)
        } else {
            self.text.search_forward(include_current || skip_selection)
        };

        if !found {
            self.search.status = "No matches".into();

            return;
        }

        let position = self.text.cursor();
        let wrapped = !include_current
            && if backwards {
                position >= before
            } else {
                position <= before
            };
        self.select_match();
        self.search.status = format!(
            "{}Line {}, column {}",
            if wrapped { "Wrapped · " } else { "" },
            position.0 + 1,
            position.1 + 1,
        );
    }

    fn select_match(&mut self) {
        let column = self.text.cursor().1;
        self.advance_match();

        // Keep the cursor at the start so the next search includes adjacent matches.
        self.text.start_selection();

        self.move_in_line(column);
    }

    fn advance_match(&mut self) {
        self.move_in_line(self.text.cursor().1 + self.search.query.lines()[0].chars().count());
    }

    fn move_in_line(&mut self, column: usize) {
        let (row, current) = (self.text.cursor().0, self.text.cursor().1);

        if let (Ok(row), Ok(column)) = (u16::try_from(row), u16::try_from(column)) {
            self.text.move_cursor(CursorMove::Jump(row, column));
        } else if column == 0 {
            self.text.move_cursor(CursorMove::Head);
        } else if column == self.text.lines()[row].chars().count() {
            self.text.move_cursor(CursorMove::End);
        } else {
            // Jump accepts u16; relative moves retain larger document coordinates.
            let direction = if column < current {
                CursorMove::Back
            } else {
                CursorMove::Forward
            };

            for _ in 0..column.abs_diff(current) {
                self.text.move_cursor(direction);
            }
        }
    }

    fn replace_match(&mut self) {
        if !self.prepare_search() {
            return;
        }

        self.text.cancel_selection();

        if !self.text.search_forward(true) {
            self.search.status = "No matches".into();

            return;
        }

        self.select_match();

        if self.search.query.lines()[0] != self.search.replacement.lines()[0] {
            self.text.insert_str(&self.search.replacement.lines()[0]);
        } else {
            self.text.cancel_selection();
            self.advance_match();
        }

        self.search.last_query.clear();
        self.find_match(false);
        self.search.status = "Replaced 1 occurrence".into();
    }

    fn replace_all(&mut self) {
        if !self.prepare_search() {
            return;
        }

        let query = &self.search.query.lines()[0];
        let replacement = &self.search.replacement.lines()[0];
        let contents = self.contents();
        let count = contents.matches(query).count();
        let size = contents.len() - count * query.len();
        let size = size.saturating_add(count.saturating_mul(replacement.len()));

        if size > MAX_FILE as usize {
            self.search.status = "Replace All exceeds the 2 MiB edit limit".into();

            return;
        }

        if count > 0 && query != replacement {
            let updated = contents.replace(query, replacement);
            self.text.cancel_selection();
            self.home();
            self.text.start_selection();
            self.last();
            self.text.insert_str(updated);
        }

        self.search.status = format!("Replaced {count} occurrences");
    }
}
