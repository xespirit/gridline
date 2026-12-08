use super::*;

#[test]
fn copying_in_place_generates_unique_names_and_preserves_extensions_and_folders() {
    let directory = TempDirectory::new();
    let source = directory.0.join("note.txt");
    fs::write(&source, "original").unwrap();
    fs::write(directory.0.join("note (copy).txt"), "existing").unwrap();
    let copy = Operation::Copy {
        source: source.clone(),
        destination: source.clone(),
    };
    operate(&Operation::Batch(vec![copy.clone(), copy])).unwrap();
    assert_eq!(
        fs::read_to_string(directory.0.join("note (copy).txt")).unwrap(),
        "existing"
    );
    assert_eq!(
        fs::read_to_string(directory.0.join("note (copy 2).txt")).unwrap(),
        "original"
    );
    assert_eq!(
        fs::read_to_string(directory.0.join("note (copy 3).txt")).unwrap(),
        "original"
    );

    for name in ["folder.with.dots", ".hidden", "資料"] {
        let source = directory.0.join(name);
        fs::create_dir(&source).unwrap();
        fs::write(source.join("inside"), "contents").unwrap();
        operate(&Operation::Copy {
            source: source.clone(),
            destination: source,
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(directory.0.join(format!("{name} (copy)/inside"))).unwrap(),
            "contents"
        );
    }

    let before = fs::metadata(&source).unwrap().modified().unwrap();
    let message = operate(&Operation::Move {
        source: source.clone(),
        destination: source.clone(),
    })
    .unwrap();
    assert!(message.contains("nothing to move"));
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), before);
    assert_eq!(fs::read_to_string(source).unwrap(), "original");
}

#[cfg(unix)]
#[test]
fn in_place_transfers_recognize_directory_aliases_and_keep_raw_filename_bytes() {
    use std::{
        ffi::OsString,
        os::unix::{ffi::OsStringExt, fs::symlink},
    };

    let directory = TempDirectory::new();
    let actual = directory.0.join("actual");
    let alias = directory.0.join("alias");
    fs::create_dir(&actual).unwrap();
    symlink(&actual, &alias).unwrap();
    let name = OsString::from_vec(vec![b'f', 0xff, b'.', b't', b'x', b't']);
    let duplicate = OsString::from_vec(vec![
        b'f', 0xff, b' ', b'(', b'c', b'o', b'p', b'y', b')', b'.', b't', b'x', b't',
    ]);
    let source = actual.join(&name);
    fs::write(&source, "raw name").unwrap();
    operate(&Operation::Copy {
        source: source.clone(),
        destination: alias.join(&name),
    })
    .unwrap();
    assert_eq!(
        fs::read_to_string(actual.join(duplicate)).unwrap(),
        "raw name"
    );
    assert!(
        operate(&Operation::Move {
            source: source.clone(),
            destination: alias.join(&name)
        })
        .unwrap()
        .contains("nothing to move")
    );
    assert!(source.exists());
    let link = actual.join("link");
    symlink(&source, &link).unwrap();
    operate(&Operation::Copy {
        source: link.clone(),
        destination: alias.join("link"),
    })
    .unwrap();
    assert_eq!(fs::read_link(actual.join("link (copy)")).unwrap(), source);
    assert!(
        operate(&Operation::Batch(vec![Operation::Move {
            source: link.clone(),
            destination: link
        }]))
        .unwrap()
        .contains("nothing to move")
    );
}

#[test]
fn nested_folders_copy_move_and_delete_without_losing_file_contents() {
    let directory = TempDirectory::new();
    let source = directory.0.join("source");
    let copied = directory.0.join("copied");
    let moved = directory.0.join("moved");
    fs::create_dir_all(source.join("資料/nested")).unwrap();
    fs::create_dir(source.join("empty")).unwrap();
    fs::write(source.join("資料/nested/hello 🦀.txt"), "hello").unwrap();
    fs::write(source.join(".hidden"), "hidden").unwrap();
    operate(&Operation::Copy {
        source: source.clone(),
        destination: copied.clone(),
    })
    .unwrap();
    operate(&Operation::Move {
        source: source.clone(),
        destination: moved.clone(),
    })
    .unwrap();
    assert!(!source.exists());

    for target in [&copied, &moved] {
        assert_eq!(
            fs::read_to_string(target.join("資料/nested/hello 🦀.txt")).unwrap(),
            "hello"
        );
        assert_eq!(
            fs::read_to_string(target.join(".hidden")).unwrap(),
            "hidden"
        );
        assert!(target.join("empty").is_dir());
    }

    operate(&Operation::Delete(moved.clone())).unwrap();
    assert!(!moved.exists());
    assert!(copied.join("資料/nested/hello 🦀.txt").exists());
}

#[test]
fn a_folder_cannot_be_copied_or_moved_into_itself_or_merge_with_an_existing_folder() {
    let directory = TempDirectory::new();
    let source = directory.0.join("source");
    fs::create_dir_all(source.join("nested")).unwrap();
    fs::write(source.join("keep"), "data").unwrap();

    for operation in [
        Operation::Copy {
            source: source.clone(),
            destination: source.join("nested/copy"),
        },
        Operation::Move {
            source: source.clone(),
            destination: source.join("nested/move"),
        },
    ] {
        assert_eq!(
            operate(&operation).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
    }

    assert_eq!(fs::read_dir(source.join("nested")).unwrap().count(), 0);
    let destination = directory.0.join("exists");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("untouched"), "keep").unwrap();
    assert_eq!(
        operate(&Operation::Copy {
            source: source.clone(),
            destination: destination.clone()
        })
        .unwrap_err()
        .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(
        fs::read_to_string(destination.join("untouched")).unwrap(),
        "keep"
    );
    assert_eq!(fs::read_to_string(source.join("keep")).unwrap(), "data");
}

#[test]
fn invalid_group_deletion_and_self_copy_are_rejected_before_changing_items() {
    let directory = TempDirectory::new();
    let first = directory.0.join("first");
    let folder = directory.0.join("folder");
    fs::write(&first, "keep").unwrap();
    fs::create_dir(&folder).unwrap();

    assert!(
        operate(&Operation::Batch(vec![
            Operation::Delete(first.clone()),
            Operation::Delete(directory.0.join("missing"))
        ]))
        .is_err()
    );
    assert!(first.exists());
    assert!(
        operate(&Operation::Batch(vec![
            Operation::Copy {
                source: first.clone(),
                destination: directory.0.join("first-copy")
            },
            Operation::Copy {
                source: folder.clone(),
                destination: folder.join("recursive")
            },
        ]))
        .is_err()
    );
    assert!(!directory.0.join("first-copy").exists());
    assert!(!folder.join("recursive").exists());
}

#[cfg(unix)]
#[test]
fn symlinks_are_copied_as_links_and_recursive_deletion_preserves_their_targets() {
    use std::os::unix::fs::symlink;

    let directory = TempDirectory::new();
    let source = directory.0.join("source");
    let copied = directory.0.join("copied");
    let moved = directory.0.join("moved");
    let outside = directory.0.join("outside");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), "external").unwrap();
    fs::write(source.join("local"), "local").unwrap();
    symlink("local", source.join("relative")).unwrap();
    symlink("missing", source.join("broken")).unwrap();
    symlink(".", source.join("loop")).unwrap();
    symlink(&outside, source.join("external")).unwrap();
    operate(&Operation::Copy {
        source: source.clone(),
        destination: copied.clone(),
    })
    .unwrap();

    for (name, target) in [("relative", "local"), ("broken", "missing"), ("loop", ".")] {
        assert_eq!(
            fs::read_link(copied.join(name)).unwrap(),
            std::path::Path::new(target)
        );
    }

    assert_eq!(fs::read_link(copied.join("external")).unwrap(), outside);
    operate(&Operation::Move {
        source: source.clone(),
        destination: moved.clone(),
    })
    .unwrap();
    operate(&Operation::Delete(moved)).unwrap();
    operate(&Operation::Delete(copied)).unwrap();
    assert_eq!(
        fs::read_to_string(outside.join("keep")).unwrap(),
        "external"
    );

    let alias = directory.0.join("alias");
    symlink(&outside, &alias).unwrap();
    assert_eq!(
        operate(&Operation::Copy {
            source: outside.clone(),
            destination: alias.join("recursive")
        })
        .unwrap_err()
        .kind(),
        ErrorKind::InvalidInput
    );
    operate(&Operation::Delete(alias)).unwrap();
    assert!(outside.join("keep").exists());
}

#[cfg(unix)]
#[test]
fn directory_and_file_permissions_survive_copy_and_move() {
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDirectory::new();
    let source = directory.0.join("source");
    let destination = directory.0.join("destination");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("run"), "executable").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o750)).unwrap();
    fs::set_permissions(source.join("run"), fs::Permissions::from_mode(0o751)).unwrap();
    operate(&Operation::Move {
        source,
        destination: destination.clone(),
    })
    .unwrap();
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(
        fs::metadata(destination.join("run"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o751
    );
}

#[cfg(unix)]
#[test]
fn special_files_inside_a_selected_folder_stop_the_whole_group_before_copying() {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let directory = TempDirectory::new();
    let first = directory.0.join("first");
    let folder = directory.0.join("folder");
    fs::write(&first, "keep").unwrap();
    fs::create_dir(&folder).unwrap();
    let fifo = CString::new(folder.join("pipe").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let operation = Operation::Batch(vec![
        Operation::Copy {
            source: first.clone(),
            destination: directory.0.join("first-copy"),
        },
        Operation::Move {
            source: folder.clone(),
            destination: directory.0.join("folder-copy"),
        },
    ]);
    let error = operate(&operation).unwrap_err();

    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert!(error.to_string().contains("pipe"));
    assert!(!directory.0.join("first-copy").exists());
    assert!(!directory.0.join("folder-copy").exists());
    assert!(first.exists());
    assert!(folder.join("pipe").exists());
}
