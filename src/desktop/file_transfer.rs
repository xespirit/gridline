use std::path::PathBuf;

use super::{App, AppId, Confirm, Desktop, Dialog};
use crate::files::{Operation, SAME_DIRECTORY_MOVE_NOTICE};

pub(super) const FILE_BUSY_NOTICE: &str = "A file operation is already running";

impl Desktop {
    pub(super) fn request_file_transfer(
        &mut self,
        app: AppId,
        pane: usize,
        sources: Vec<PathBuf>,
        destination: PathBuf,
        moving: bool,
    ) {
        let Some(App::Files(files)) = self.apps.get(&app) else {
            return;
        };

        if files.busy {
            self.notice = FILE_BUSY_NOTICE.into();

            return;
        }

        if files.panels[pane].loading || sources.is_empty() {
            return;
        }

        let same_directory = sources
            .iter()
            .all(|source| source.parent() == Some(destination.as_path()));

        if moving && same_directory {
            self.notice = SAME_DIRECTORY_MOVE_NOTICE.into();

            return;
        }

        let label = if sources.len() == 1 {
            sources[0].display().to_string()
        } else {
            format!("{} selected items", sources.len())
        };
        let message = if !moving && same_directory {
            format!(
                "Duplicate {label}, including folder contents, in {}? New copies receive unique names such as name (copy). Existing items are protected.",
                destination.display()
            )
        } else {
            format!(
                "{} {label}, including folder contents, to {}? Existing items are protected.",
                if moving { "Move" } else { "Copy" },
                destination.display()
            )
        };

        if let Some(operation) = Operation::transfer(sources, &destination, moving) {
            self.dialog_accept = false;
            self.dialog = Some(Dialog::Confirm {
                message,
                action: Confirm::Operation(app, operation),
            });
        }
    }
}
