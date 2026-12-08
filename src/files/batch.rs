use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    Operation, operate_prepared,
    transfer::{self, validate_transfer},
};

impl Operation {
    pub fn transfer(sources: Vec<PathBuf>, directory: &Path, moving: bool) -> Option<Self> {
        let operations = sources
            .into_iter()
            .filter_map(|source| {
                let destination = directory.join(source.file_name()?);

                Some(if moving {
                    Self::Move {
                        source,
                        destination,
                    }
                } else {
                    Self::Copy {
                        source,
                        destination,
                    }
                })
            })
            .collect();

        Self::group(operations)
    }

    pub(super) fn group(mut operations: Vec<Self>) -> Option<Self> {
        match operations.len() {
            0 => None,
            1 => operations.pop(),
            _ => Some(Self::Batch(operations)),
        }
    }
}

/// Validate the whole group before writing; races can still cause a later failure.
pub(super) fn operate_batch(operations: &[Operation]) -> io::Result<String> {
    let mut reserved = BTreeSet::new();
    let operations = operations
        .iter()
        .map(|operation| transfer::prepare(operation, &mut reserved))
        .collect::<io::Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();

    if operations.is_empty() {
        return Ok(transfer::SAME_DIRECTORY_MOVE_NOTICE.into());
    }

    for operation in &operations {
        match operation {
            Operation::Copy {
                source,
                destination,
            }
            | Operation::Move {
                source,
                destination,
            } => {
                validate_transfer(source, destination).map_err(|error| {
                    io::Error::new(error.kind(), format!("{error}; no items changed"))
                })?;
            }

            Operation::Delete(path) => {
                fs::symlink_metadata(path)?;
            }

            _ => return Err(io::Error::other("Unsupported grouped file operation")),
        }
    }

    for (completed, operation) in operations.iter().enumerate() {
        operate_prepared(operation).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("{completed}/{} items completed: {error}", operations.len()),
            )
        })?;
    }

    Ok(format!("Completed operation on {} items", operations.len()))
}
