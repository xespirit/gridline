use std::fs::Metadata;

pub(super) fn modified(metadata: &Metadata) -> String {
    #[cfg(unix)]
    {
        use std::{mem::MaybeUninit, time::UNIX_EPOCH};

        let Some(time) = metadata.modified().ok() else {
            return "-".into();
        };

        let seconds = match time.duration_since(UNIX_EPOCH) {
            Ok(duration) => i64::try_from(duration.as_secs()).ok(),
            Err(error) => i64::try_from(error.duration().as_secs())
                .ok()
                .and_then(|seconds| seconds.checked_neg())
                .and_then(|seconds| {
                    seconds.checked_sub(i64::from(error.duration().subsec_nanos() > 0))
                }),
        };

        let Some(seconds) = seconds.and_then(|seconds| libc::time_t::try_from(seconds).ok()) else {
            return "-".into();
        };

        let mut date = MaybeUninit::<libc::tm>::uninit();

        // gmtime_r writes to our buffer and does not use shared timezone state.
        let date = unsafe {
            if libc::gmtime_r(&seconds, date.as_mut_ptr()).is_null() {
                return "-".into();
            }

            date.assume_init()
        };

        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            date.tm_year + 1900,
            date.tm_mon + 1,
            date.tm_mday,
            date.tm_hour,
            date.tm_min
        )
    }

    #[cfg(not(unix))]
    {
        let _ = metadata;

        "-".into()
    }
}

pub(super) fn permissions(metadata: &Metadata) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mode = metadata.permissions().mode();
        let kind = match mode & libc::S_IFMT {
            libc::S_IFDIR => 'd',
            libc::S_IFLNK => 'l',
            libc::S_IFIFO => 'p',
            libc::S_IFSOCK => 's',
            libc::S_IFCHR => 'c',
            libc::S_IFBLK => 'b',
            _ => '-',
        };

        let mut text = String::from(kind);

        for (shift, special) in [(6, 0o4000), (3, 0o2000), (0, 0o1000)] {
            text.push(if mode & (4 << shift) != 0 { 'r' } else { '-' });
            text.push(if mode & (2 << shift) != 0 { 'w' } else { '-' });

            let executable = mode & (1 << shift) != 0;
            text.push(match (mode & special != 0, executable, shift == 0) {
                (true, true, false) => 's',
                (true, false, false) => 'S',
                (true, true, true) => 't',
                (true, false, true) => 'T',
                (false, true, _) => 'x',
                (false, false, _) => '-',
            });
        }

        text
    }

    #[cfg(not(unix))]
    {
        if metadata.permissions().readonly() {
            "read-only"
        } else {
            "read-write"
        }
        .into()
    }
}
