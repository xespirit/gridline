mod support;
#[path = "files_and_editor/transfers.rs"]
mod transfers;

use std::{fs, io::ErrorKind};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gridline::{
    editor::{Editor, atomic_write, read_text},
    files::{Files, Operation, list, operate},
};

use support::{TempDirectory, wait_until};

#[test]
fn grouped_operations_validate_all_targets_before_changing_files() {
    let directory = TempDirectory::new();
    let first = directory.0.join("first.txt");
    let second = directory.0.join("second.txt");
    let first_copy = directory.0.join("first-copy.txt");
    let second_copy = directory.0.join("second-copy.txt");
    fs::write(&first, "first").unwrap();
    fs::write(&second, "second").unwrap();
    fs::write(&second_copy, "keep existing").unwrap();
    let copies = Operation::Batch(vec![
        Operation::Copy {
            source: first.clone(),
            destination: first_copy.clone(),
        },
        Operation::Copy {
            source: second.clone(),
            destination: second_copy.clone(),
        },
    ]);

    assert_eq!(
        operate(&copies).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert!(!first_copy.exists());
    assert_eq!(fs::read_to_string(&second_copy).unwrap(), "keep existing");
    fs::remove_file(&second_copy).unwrap();
    fs::remove_file(&second).unwrap();
    assert_eq!(operate(&copies).unwrap_err().kind(), ErrorKind::NotFound);
    assert!(!first_copy.exists());
    fs::create_dir(&second).unwrap();
    operate(&copies).unwrap();
    assert!(first_copy.is_file());
    assert!(second_copy.is_dir());
    fs::write(second.join("keep"), "protected").unwrap();
    let deletion = Operation::Batch(vec![
        Operation::Delete(first.clone()),
        Operation::Delete(second.clone()),
    ]);
    operate(&deletion).unwrap();
    assert!(!first.exists());
    assert!(!second.exists());
}

#[test]
fn grouped_failure_reports_completed_items_and_never_overwrites_a_destination() {
    let directory = TempDirectory::new();
    let first = directory.0.join("first.txt");
    let second = directory.0.join("second.txt");
    let destination = directory.0.join("shared.txt");
    fs::write(&first, "first").unwrap();
    fs::write(&second, "second").unwrap();
    let operation = Operation::Batch(vec![
        Operation::Copy {
            source: first.clone(),
            destination: destination.clone(),
        },
        Operation::Copy {
            source: second.clone(),
            destination: destination.clone(),
        },
    ]);
    let error = operate(&operation).unwrap_err();

    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert!(error.to_string().contains("1/2 items completed"));
    assert_eq!(fs::read_to_string(destination).unwrap(), "first");
    assert!(first.exists());
    assert!(second.exists());
}

#[test]
fn file_panels_navigate_independently_and_preserve_unicode_paths() {
    let directory = TempDirectory::new();
    let nested = directory.0.join("資料");
    fs::create_dir(&nested).unwrap();
    fs::write(directory.0.join("hello 🦀.txt"), "hello").unwrap();

    let mut files = Files::new(directory.0.clone());

    wait_until(|| {
        files.poll();

        files.panels.iter().all(|panel| !panel.loading)
    });

    let index = files.panels[0]
        .entries
        .iter()
        .position(|entry| entry.path == nested)
        .unwrap();

    files.panels[0].selection.select(Some(index));
    assert_eq!(files.enter(), None);

    wait_until(|| {
        files.poll();

        !files.panels[0].loading
    });

    assert_eq!(files.panels[0].path, nested);
    assert_eq!(files.panels[1].path, directory.0);
    files.parent();

    wait_until(|| {
        files.poll();

        !files.panels[0].loading
    });

    let panel = &mut files.panels[0];
    panel.select(100);
    assert_eq!(panel.selected().unwrap().name, "hello 🦀.txt");
    assert_eq!(files.enter(), Some(directory.0.join("hello 🦀.txt")));

    files.panels[0].select(-100);
    assert!(files.panels[0].selected().unwrap().parent);
    assert!(files.transfer(false).is_none());
    assert!(files.transfer(true).is_none());
}

#[test]
fn refresh_notifications_preserve_pending_navigation_and_reload_visible_entries() {
    let directory = TempDirectory::new();
    let nested = directory.0.join("nested");
    fs::create_dir(&nested).unwrap();

    let mut files = Files::new(directory.0.clone());
    wait_until(|| {
        files.poll();

        files.panels.iter().all(|panel| !panel.loading)
    });

    files.navigate(0, nested.clone());
    fs::write(directory.0.join("created.txt"), "new").unwrap();
    files.refresh_directory(&directory.0);
    wait_until(|| {
        files.poll();

        files.panels.iter().all(|panel| !panel.loading)
    });
    assert_eq!(files.panels[0].path, nested);
    assert_eq!(files.panels[0].entries.len(), 1);
    assert!(
        files.panels[1]
            .entries
            .iter()
            .any(|entry| entry.name == "created.txt")
    );
    assert!(files.panels[0].selected().is_none());
    assert!(files.panels[1].selected().unwrap().parent);

    files.navigate(1, nested.clone());
    fs::write(nested.join("created-during-navigation.txt"), "new").unwrap();
    files.refresh_directory(&nested);
    wait_until(|| {
        files.poll();

        files.panels.iter().all(|panel| !panel.loading)
    });

    for panel in &files.panels {
        assert_eq!(panel.path, nested);
        assert!(
            panel
                .entries
                .iter()
                .any(|entry| entry.name == "created-during-navigation.txt")
        );
    }
}

#[test]
fn failed_navigation_keeps_the_previous_directory_usable() {
    let directory = TempDirectory::new();
    let mut files = Files::new(directory.0.clone());

    wait_until(|| {
        files.poll();

        files.panels.iter().all(|panel| !panel.loading)
    });

    let missing = directory.0.join("missing");
    files.navigate(0, missing);

    let mut message = None;

    wait_until(|| {
        let (_, notice) = files.poll();
        message = message.take().or(notice);

        !files.panels[0].loading
    });

    assert_eq!(files.panels[0].path, directory.0);
    assert!(message.unwrap().contains("Cannot read"));
    assert!(list(&directory.0.join("missing")).is_err());
}

#[test]
fn copy_and_move_protect_existing_data_and_delete_includes_directory_contents() {
    let directory = TempDirectory::new();
    let source = directory.0.join("source");
    let destination = directory.0.join("destination");
    fs::write(&source, "original data").unwrap();

    let copy = Operation::Copy {
        source: source.clone(),
        destination: destination.clone(),
    };

    operate(&copy).unwrap();
    assert_eq!(fs::read_to_string(&destination).unwrap(), "original data");
    assert_eq!(operate(&copy).unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert!(source.exists());

    let moved = directory.0.join("moved");
    operate(&Operation::Move {
        source: source.clone(),
        destination: moved.clone(),
    })
    .unwrap();
    assert!(!source.exists());
    assert_eq!(fs::read_to_string(&moved).unwrap(), "original data");

    let folder = directory.0.join("folder");
    operate(&Operation::Mkdir(folder.clone())).unwrap();
    fs::write(folder.join("keep"), "data").unwrap();
    operate(&Operation::Copy {
        source: folder.clone(),
        destination: directory.0.join("copy"),
    })
    .unwrap();
    assert_eq!(
        fs::read_to_string(directory.0.join("copy/keep")).unwrap(),
        "data"
    );
    operate(&Operation::Delete(folder.clone())).unwrap();
    operate(&Operation::Delete(moved)).unwrap();
    assert!(!folder.exists());
}

#[test]
fn worker_operations_report_success_and_errors_then_refresh_panels() {
    let directory = TempDirectory::new();
    let mut files = Files::new(directory.0.clone());
    let new_folder = directory.0.join("new");
    files.perform(Operation::Mkdir(new_folder.clone()));
    files.perform(Operation::Mkdir(directory.0.join("ignored-while-busy")));

    let mut notices = Vec::new();

    wait_until(|| {
        if let (_, Some(notice)) = files.poll() {
            notices.push(notice);
        }

        !files.busy && files.panels.iter().all(|panel| !panel.loading)
    });

    assert!(new_folder.is_dir());
    assert!(!directory.0.join("ignored-while-busy").exists());
    assert!(notices.iter().any(|notice| notice.contains("Created")));

    files.perform(Operation::Mkdir(new_folder));

    wait_until(|| {
        if let (_, Some(notice)) = files.poll() {
            notices.push(notice);
        }

        !files.busy && files.panels.iter().all(|panel| !panel.loading)
    });

    assert!(notices.iter().any(|notice| notice.contains("failed")));
}

#[test]
fn editor_preserves_line_endings_and_edits_made_during_a_save() {
    let directory = TempDirectory::new();
    let path = directory.0.join("note.txt");
    fs::write(&path, "first\r\nsecond\r\n").unwrap();

    let mut editor = Editor::open(path.clone());
    editor.paste("ignored while loading");
    editor.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    editor.save(path.clone());

    wait_until(|| {
        editor.poll();

        !editor.loading
    });

    assert_eq!(editor.contents(), "first\nsecond\n");
    assert!(!editor.dirty());
    editor.paste("new ");
    assert!(editor.dirty());
    editor.save(path.clone());
    editor.save(path.clone());
    editor.paste("later ");

    wait_until(|| {
        editor.poll();

        !editor.saving
    });

    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .starts_with("new first\r\n")
    );
    assert!(
        editor.dirty(),
        "new edits must not be marked saved by an older snapshot"
    );
    editor.save(path.clone());

    wait_until(|| {
        editor.poll();

        !editor.saving
    });

    assert!(!editor.dirty());
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .starts_with("new later first\r\n")
    );
}

#[test]
fn new_editor_saves_without_overwriting_an_unrelated_file() {
    let directory = TempDirectory::new();
    let path = directory.0.join("new.txt");
    let mut editor = Editor::default();
    editor.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    editor.save(path.clone());

    wait_until(|| {
        editor.poll();

        !editor.saving
    });

    assert_eq!(fs::read_to_string(&path).unwrap(), "x");
    assert_eq!(editor.path.as_ref(), Some(&path));
    assert!(!editor.dirty());

    let existing = directory.0.join("existing");
    fs::write(&existing, "preserve").unwrap();
    editor.save(existing.clone());

    let mut notice = None;

    wait_until(|| {
        let (_, message) = editor.poll();
        notice = notice.take().or(message);

        !editor.saving
    });

    assert!(notice.unwrap().contains("Cannot save"));
    assert_eq!(fs::read_to_string(existing).unwrap(), "preserve");
    assert_eq!(editor.path.as_ref(), Some(&path));
}

#[test]
fn invalid_or_large_files_and_failed_saves_report_errors() {
    let directory = TempDirectory::new();
    let binary = directory.0.join("binary");
    fs::write(&binary, [0xff, 0xfe]).unwrap();
    assert!(read_text(&binary).is_err());
    fs::write(&binary, "has\0nul").unwrap();
    assert!(read_text(&binary).is_err());
    fs::write(&binary, vec![b'a'; 2 * 1024 * 1024 + 1]).unwrap();
    assert!(read_text(&binary).is_err());
    assert!(read_text(&directory.0).is_err());
    assert!(atomic_write(&directory.0, b"text", true).is_err());
    assert!(atomic_write(&directory.0.join("missing/child"), b"text", false).is_err());

    let mut editor = Editor::open(directory.0.join("missing"));
    let mut notice = None;

    wait_until(|| {
        let (_, message) = editor.poll();
        notice = notice.take().or(message);

        !editor.loading
    });

    assert!(editor.path.is_none());
    assert!(!editor.dirty());
    assert!(notice.unwrap().contains("Cannot open"));
}

#[cfg(unix)]
#[test]
fn opening_a_fifo_reports_an_error_instead_of_waiting_for_a_writer() {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let directory = TempDirectory::new();
    let path = directory.0.join("pipe");
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();

    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(read_text(&path).is_err());

    let mut editor = Editor::open(path);
    let mut notice = None;

    wait_until(|| {
        let (_, message) = editor.poll();
        notice = notice.take().or(message);

        !editor.loading
    });

    assert!(notice.unwrap().contains("regular UTF-8 text file"));
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_overwritten_and_non_utf8_paths_survive_discovery() {
    use std::{
        ffi::OsString,
        os::unix::{ffi::OsStringExt, fs::symlink},
    };

    let directory = TempDirectory::new();
    let source = directory.0.join(OsString::from_vec(vec![b'a', 0xff]));
    fs::write(&source, "keep").unwrap();

    let link = directory.0.join("link");
    symlink(&source, &link).unwrap();

    assert!(
        list(&directory.0)
            .unwrap()
            .iter()
            .any(|entry| entry.path == source)
    );
    assert!(atomic_write(&link, b"replace", true).is_err());
    operate(&Operation::Copy {
        source: link.clone(),
        destination: directory.0.join("copy"),
    })
    .unwrap();
    assert_eq!(fs::read_link(directory.0.join("copy")).unwrap(), source);
    operate(&Operation::Delete(link)).unwrap();
    assert_eq!(read_text(&source).unwrap(), "keep");
}

#[cfg(unix)]
#[test]
fn listing_distinguishes_executables_and_follows_folder_links_without_losing_broken_links() {
    use std::os::unix::{
        ffi::OsStringExt,
        fs::{PermissionsExt, symlink},
    };

    let directory = TempDirectory::new();
    let folder = directory.0.join("folder");
    fs::create_dir(&folder).unwrap();

    let executable = directory
        .0
        .join(std::ffi::OsString::from_vec(b"run_\xff".to_vec()));

    fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();

    let plain = directory.0.join("plain.txt");
    fs::write(&plain, "plain").unwrap();
    symlink(&folder, directory.0.join("folder-link")).unwrap();
    symlink(&executable, directory.0.join("exec-link")).unwrap();
    symlink(directory.0.join("missing"), directory.0.join("broken-link")).unwrap();

    let entries = list(&directory.0).unwrap();
    let get = |name: &std::ffi::OsStr| entries.iter().find(|entry| entry.name == name).unwrap();
    assert!(get(executable.file_name().unwrap()).executable);
    assert!(!get(std::ffi::OsStr::new("plain.txt")).executable);
    assert!(get(std::ffi::OsStr::new("folder-link")).directory);
    assert!(!get(std::ffi::OsStr::new("folder-link")).executable);
    assert!(get(std::ffi::OsStr::new("exec-link")).executable);
    assert!(!get(std::ffi::OsStr::new("broken-link")).executable);
}

#[cfg(unix)]
#[test]
fn listings_cache_utc_dates_and_unix_modes_for_details_without_following_link_permissions() {
    use std::{
        fs::{File, FileTimes},
        os::unix::fs::{PermissionsExt, symlink},
        time::{Duration, UNIX_EPOCH},
    };

    let directory = TempDirectory::new();
    let path = directory.0.join("sample");
    fs::write(&path, "sample").unwrap();

    let file = File::open(&path).unwrap();
    let entry = || {
        list(&directory.0)
            .unwrap()
            .into_iter()
            .find(|entry| entry.path == path)
            .unwrap()
    };

    for (modified, expected) in [
        (UNIX_EPOCH, "1970-01-01 00:00"),
        (
            UNIX_EPOCH + Duration::from_secs(946_684_800),
            "2000-01-01 00:00",
        ),
        (UNIX_EPOCH - Duration::from_millis(1), "1969-12-31 23:59"),
    ] {
        file.set_times(FileTimes::new().set_modified(modified))
            .unwrap();
        assert_eq!(entry().modified, expected);
    }

    for (mode, expected) in [
        (0o640, "-rw-r-----"),
        (0o755, "-rwxr-xr-x"),
        (0o4755, "-rwsr-xr-x"),
        (0o4644, "-rwSr--r--"),
        (0o2755, "-rwxr-sr-x"),
        (0o2644, "-rw-r-Sr--"),
        (0o1755, "-rwxr-xr-t"),
        (0o1644, "-rw-r--r-T"),
    ] {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(entry().permissions, expected);
    }

    symlink(&path, directory.0.join("link")).unwrap();

    let folder = directory.0.join("folder");
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o750)).unwrap();

    let entries = list(&directory.0).unwrap();
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.name == "link")
            .unwrap()
            .permissions,
        "lrwxrwxrwx"
    );
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.name == "folder")
            .unwrap()
            .permissions,
        "drwxr-x---"
    );
    assert_eq!(entries[0].permissions, "-");
    assert_eq!(entries[0].modified, "-");
}

#[test]
fn file_kinds_distinguish_display_types_and_preserve_executable_and_directory_priority() {
    use gridline::files::FileKind;

    let directory = TempDirectory::new();

    for (name, expected) in [
        ("notes.TXT", FileKind::Text),
        ("README", FileKind::Text),
        ("main.rs", FileKind::Code),
        ("Dockerfile", FileKind::Code),
        ("settings.toml", FileKind::Config),
        (".env", FileKind::Config),
        ("photo.PNG", FileKind::Image),
        ("backup.tar.gz", FileKind::Archive),
        ("data.bin", FileKind::File),
    ] {
        let path = directory.0.join(name);
        fs::write(&path, "sample").unwrap();

        let entry = list(&directory.0)
            .unwrap()
            .into_iter()
            .find(|entry| entry.path == path)
            .unwrap();

        assert_eq!(entry.kind(), expected, "{name}");
    }

    let folder = directory.0.join("folder.txt");
    fs::create_dir(&folder).unwrap();

    let entries = list(&directory.0).unwrap();
    assert_eq!(entries[0].kind(), FileKind::Parent);
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.path == folder)
            .unwrap()
            .kind(),
        FileKind::Directory
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let script = directory.0.join("run.txt");
        fs::write(&script, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let entry = list(&directory.0)
            .unwrap()
            .into_iter()
            .find(|entry| entry.path == script)
            .unwrap();

        assert_eq!(entry.kind(), FileKind::Executable);
    }
}
