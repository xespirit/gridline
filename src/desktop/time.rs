#[cfg(unix)]
use std::ffi::CStr;

const SECONDS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;
const HOURS_PER_DAY: u64 = 24;
const SECONDS_PER_HOUR: u64 = SECONDS_PER_MINUTE * MINUTES_PER_HOUR;
const UTC_ABBREVIATION: &str = "UTC";
#[cfg(unix)]
const TIMEZONE_BUFFER_CAPACITY: usize = 128;
#[cfg(unix)]
const TIMEZONE_ABBREVIATION_FORMAT: &CStr = c"%Z";

pub(super) fn local_clock(seconds: u64) -> String {
    if let Some((hour, minute, zone)) = local_time(seconds) {
        format_local(hour, minute, &zone)
    } else {
        format_local(
            (seconds / SECONDS_PER_HOUR % HOURS_PER_DAY) as i32,
            (seconds / SECONDS_PER_MINUTE % MINUTES_PER_HOUR) as i32,
            UTC_ABBREVIATION,
        )
    }
}

#[cfg(unix)]
fn local_time(seconds: u64) -> Option<(i32, i32, String)> {
    let seconds = libc::time_t::try_from(seconds).ok()?;
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();

    // Both pointers are valid for the call; localtime_r initializes our own buffer.
    let result = unsafe { libc::localtime_r(&seconds, local.as_mut_ptr()) };

    if result.is_null() {
        return None;
    }

    let local = unsafe { local.assume_init() };
    let mut zone = [0; TIMEZONE_BUFFER_CAPACITY];
    // strftime writes a bounded, NUL-terminated abbreviation when one is known.
    let length = unsafe {
        libc::strftime(
            zone.as_mut_ptr(),
            zone.len(),
            TIMEZONE_ABBREVIATION_FORMAT.as_ptr(),
            &local,
        )
    };
    let zone = if length == 0 {
        String::new()
    } else {
        unsafe { CStr::from_ptr(zone.as_ptr()) }
            .to_str()
            .unwrap_or_default()
            .to_owned()
    };

    Some((local.tm_hour, local.tm_min, zone))
}

#[cfg(not(unix))]
fn local_time(_seconds: u64) -> Option<(i32, i32, String)> {
    None
}

fn format_local(hour: i32, minute: i32, zone: &str) -> String {
    let time = format!("{hour:02}:{minute:02}");
    let zone = zone.trim();

    if zone.is_empty() {
        time
    } else {
        format!("{time} {zone}")
    }
}

pub(super) fn current_clock() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    local_clock(seconds)
}

#[cfg(all(test, unix))]
mod tests {
    use super::{format_local, local_clock};

    const CLOCK_PROBE_ENV: &str = "GRIDLINE_TEST_LOCAL_CLOCK";
    const CLOCK_SECONDS_ENV: &str = "GRIDLINE_TEST_CLOCK_SECONDS";
    const CLOCK_PROBE_TEST: &str =
        "desktop::time::tests::local_clock_uses_system_zone_offsets_rollovers_and_dst";

    #[test]
    fn local_clock_uses_system_zone_offsets_rollovers_and_dst() {
        if let Ok(expected) = std::env::var(CLOCK_PROBE_ENV) {
            let seconds = std::env::var(CLOCK_SECONDS_ENV).unwrap().parse().unwrap();
            assert_eq!(local_clock(seconds), expected);

            return;
        }

        for (timezone, seconds, expected) in [
            ("UTC0", 0, "00:00 UTC"),
            ("ICT-7", 0, "07:00 ICT"),
            ("NPT-5:45", 0, "05:45 NPT"),
            ("EST5EDT,M3.2.0/2,M11.1.0/2", 1_704_067_200, "19:00 EST"),
            ("EST5EDT,M3.2.0/2,M11.1.0/2", 1_719_792_000, "20:00 EDT"),
        ] {
            // Set TZ only in isolated processes, never in the threaded test runner.
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", CLOCK_PROBE_TEST])
                .env("TZ", timezone)
                .env(CLOCK_PROBE_ENV, expected)
                .env(CLOCK_SECONDS_ENV, seconds.to_string())
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }

    #[test]
    fn unrepresentable_local_time_has_a_labeled_utc_fallback() {
        assert!(local_clock(u64::MAX).ends_with(" UTC"));
        assert!(local_clock(i64::MAX as u64).ends_with(" UTC"));
    }

    #[test]
    fn unavailable_timezone_omits_the_suffix_and_spacing() {
        assert_eq!(format_local(6, 7, ""), "06:07");
        assert_eq!(format_local(6, 7, "  "), "06:07");
        assert_eq!(format_local(6, 7, "ICT"), "06:07 ICT");
    }
}
