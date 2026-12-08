use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use super::Operation;

const MAX_DUPLICATE_NAMES: usize = 10_000;
const COPY_SUFFIX: &str = " (copy)";
pub(crate) const SAME_DIRECTORY_MOVE_NOTICE: &str =
    "Items are already in this directory; nothing to move.";

/// Compare directory identities without following the final item (which may be a link).
fn same_location(source: &Path, destination: &Path) -> io::Result<bool> {
    if source.file_name() != destination.file_name() {
        return Ok(false);
    }

    let parent = |path: &Path| {
        fs::canonicalize(
            path.parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )
    };

    Ok(parent(source)? == parent(destination)?)
}

pub(super) fn prepare(
    operation: &Operation,
    reserved: &mut BTreeSet<PathBuf>,
) -> io::Result<Option<Operation>> {
    match operation {
        Operation::Copy {
            source,
            destination,
        } => {
            let destination = if same_location(source, destination)? {
                duplicate_destination(source, destination, reserved)?
            } else {
                destination.clone()
            };

            reserved.insert(destination.clone());

            Ok(Some(Operation::Copy {
                source: source.clone(),
                destination,
            }))
        }

        Operation::Move {
            source,
            destination,
        } if same_location(source, destination)? => {
            fs::symlink_metadata(source)?;

            Ok(None)
        }

        _ => Ok(Some(operation.clone())),
    }
}

fn duplicate_destination(
    source: &Path,
    destination: &Path,
    reserved: &BTreeSet<PathBuf>,
) -> io::Result<PathBuf> {
    let metadata = fs::symlink_metadata(source)?;
    let basename = source
        .file_name()
        .ok_or_else(|| io::Error::other("Missing filename"))?;
    let extension = (!metadata.is_dir()).then(|| source.extension()).flatten();
    let stem = if extension.is_some() {
        source.file_stem().unwrap_or(basename)
    } else {
        basename
    };

    for number in 1..=MAX_DUPLICATE_NAMES {
        let mut name = OsString::from(stem);
        name.push(if number == 1 {
            COPY_SUFFIX.to_owned()
        } else {
            format!(" (copy {number})")
        });

        if let Some(extension) = extension {
            name.push(".");
            name.push(extension);
        }

        let candidate = destination.with_file_name(name);

        if reserved.contains(&candidate) {
            continue;
        }

        match fs::symlink_metadata(&candidate) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No unused copy name is available",
    ))
}

pub(super) fn validate_transfer(source: &Path, destination: &Path) -> io::Result<()> {
    match fs::symlink_metadata(destination) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", destination.display()),
            ));
        }

        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let metadata = fs::symlink_metadata(source)?;

    if metadata.is_dir() {
        let source_directory = fs::canonicalize(source)?;
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty());
        let destination_directory = fs::canonicalize(parent.unwrap_or(Path::new(".")))?;

        if destination_directory.starts_with(&source_directory) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Cannot copy or move {} into itself", source.display()),
            ));
        }
    }

    validate_tree(source)
}

fn validate_tree(source: &Path) -> io::Result<()> {
    let mut pending = vec![source.to_owned()];

    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path)?;

        if metadata.is_dir() {
            for entry in fs::read_dir(&path)? {
                pending.push(entry?.path());
            }
        } else if !(metadata.is_file() || cfg!(unix) && metadata.file_type().is_symlink()) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Cannot copy this file type: {}", path.display()),
            ));
        }
    }

    Ok(())
}

pub(super) fn remove_entry(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    let result = if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };

    result.map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
}

pub(super) fn copy_entry(source: &Path, destination: &Path) -> io::Result<()> {
    validate_transfer(source, destination)?;

    // Only remove destinations allocated by this copy if copying later fails.
    let mut created = false;
    let result = copy_tree(source, destination, &mut created);

    if let Err(error) = result {
        if created && let Err(cleanup) = remove_entry(destination) {
            return Err(io::Error::new(
                error.kind(),
                format!(
                    "{error}; could not remove incomplete copy {}: {cleanup}",
                    destination.display()
                ),
            ));
        }

        return Err(error);
    }

    Ok(())
}

fn copy_tree(source: &Path, destination: &Path, created: &mut bool) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    let result = (|| {
        if metadata.is_dir() {
            fs::create_dir(destination)?;
            *created = true;

            for entry in fs::read_dir(source)? {
                let entry = entry?;
                copy_tree(&entry.path(), &destination.join(entry.file_name()), created)?;
            }

            fs::set_permissions(destination, metadata.permissions())
        } else if metadata.is_file() {
            let mut input = fs::File::open(source)?;
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)?;
            *created = true;
            io::copy(&mut input, &mut output)?;
            output.set_permissions(metadata.permissions())?;

            output.sync_all()
        } else if metadata.file_type().is_symlink() {
            copy_link(source, destination)
        } else {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unsupported file type",
            ))
        }
    })();

    result.map_err(|error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("{} to {}: {error}", source.display(), destination.display()),
        )
    })
}

#[cfg(unix)]
fn copy_link(source: &Path, destination: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(source)?, destination)
}

#[cfg(not(unix))]
fn copy_link(_source: &Path, _destination: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Copying symbolic links is unavailable",
    ))
}
