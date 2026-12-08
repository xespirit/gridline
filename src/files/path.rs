use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui_textarea::TextArea;

use super::Files;

impl Files {
    pub fn edit_path(&mut self, pane: usize) {
        self.clear_click();
        self.active = pane;

        if self.panels[pane].path_input.is_none() {
            self.cancel_path_edit();

            let mut input = TextArea::new(vec![self.panels[pane].path.display().to_string()]);
            input.select_all();
            self.panels[pane].path_input = Some(input);
        }
    }

    pub fn cancel_path_edit(&mut self) {
        for panel in &mut self.panels {
            panel.path_input = None;
            panel.path_submission = None;
        }
    }

    pub fn paste_path(&mut self, text: &str) {
        let panel = &mut self.panels[self.active];

        if panel.path_submission.is_none()
            && let Some(input) = &mut panel.path_input
        {
            let text: String = text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .filter(|character| !character.is_control())
                .collect();

            input.insert_str(text);
        }
    }

    /// Inline path editing captures text before Files shortcuts such as bare Q.
    pub fn path_key(&mut self, key: KeyEvent) -> bool {
        let pane = self.active;
        let panel = &mut self.panels[pane];
        let Some(input) = &mut panel.path_input else {
            return false;
        };

        let control = key.modifiers.contains(KeyModifiers::CONTROL);

        match key.code {
            KeyCode::Esc => self.cancel_path_edit(),
            KeyCode::Tab | KeyCode::BackTab => {
                self.cancel_path_edit();
                self.active = 1 - pane;
            }

            _ if panel.path_submission.is_some() => {}
            KeyCode::Enter => {
                let value = &input.lines()[0];

                if !value.is_empty() {
                    let path = if value == &panel.path.to_string_lossy() {
                        panel.path.clone()
                    } else {
                        panel.path.join(value)
                    };

                    let input = panel.path_input.take();
                    self.navigate(pane, path);

                    let panel = &mut self.panels[pane];
                    panel.path_input = input;
                    panel.path_submission = Some(panel.generation);
                }
            }

            KeyCode::Char('a' | 'l' | 'u') if control => {
                input.select_all();

                if key.code == KeyCode::Char('u') {
                    input.cut();
                }
            }

            KeyCode::Char(character) if !control && !character.is_control() => {
                input.input(key);
            }

            KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Home
            | KeyCode::End => {
                input.input(key);
            }

            _ => {}
        }

        true
    }
}
