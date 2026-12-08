use super::Entry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Parent,
    Directory,
    Executable,
    Text,
    Code,
    Config,
    Image,
    Archive,
    File,
}

impl Entry {
    /// Display classification only; execution still depends on Unix permissions.
    pub fn kind(&self) -> FileKind {
        use FileKind::*;

        if self.parent {
            return Parent;
        }

        if self.directory {
            return Directory;
        }

        if self.executable {
            return Executable;
        }

        let extension = self
            .path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let name = self.name.to_string_lossy().to_ascii_lowercase();

        match extension.as_str() {
            "txt" | "md" | "rst" | "log" | "csv" | "tsv" => Text,
            "rs" | "c" | "h" | "cpp" | "hpp" | "py" | "js" | "ts" | "tsx" | "jsx" | "go"
            | "java" | "sh" | "bash" | "zsh" | "lua" | "rb" | "html" | "css" | "sql" => Code,

            "toml" | "json" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "xml" | "lock" | "env" => {
                Config
            }

            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => Image,
            "zip" | "tar" | "gz" | "xz" | "bz2" | "zst" | "7z" | "rar" => Archive,
            _ => match name.as_str() {
                "readme" | "license" | "changelog" => Text,
                "makefile" | "dockerfile" => Code,
                ".env" | ".gitignore" | ".bashrc" | ".zshrc" | ".profile" => Config,
                _ => File,
            },
        }
    }
}
