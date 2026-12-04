//! UTC dates, written in the log file, in the crash reports and in their file names.

use std::time::SystemTime;

/// The date for a reader, such as `2026-12-04T21:26:55.123Z`.
pub(crate) fn format_date(time: SystemTime) -> String {
    humantime::format_rfc3339_millis(time).to_string()
}

/// The date for a file name, such as `2026-12-04_21-26-55-123`.
///
/// Every character is allowed in file names on all the platforms, and file names sorted by name
/// are sorted by date.
pub(crate) fn format_file_date(time: SystemTime) -> String {
    format_date(time)
        .trim_end_matches('Z')
        .replace('T', "_")
        .replace([':', '.'], "-")
}

/// Whether `text` can be a date written by [`format_file_date`].
pub(crate) fn is_file_date(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    fn sample_time() -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(1_796_419_615_123)
    }

    #[test]
    fn formats_the_date_for_a_reader() {
        assert_eq!(format_date(sample_time()), "2026-12-04T21:26:55.123Z");
    }

    #[test]
    fn formats_the_date_for_a_file_name() {
        let date = format_file_date(sample_time());
        assert_eq!(date, "2026-12-04_21-26-55-123");
        assert!(is_file_date(&date));
    }

    #[test]
    fn rejects_text_that_is_not_a_date() {
        assert!(!is_file_date(""));
        assert!(!is_file_date("editor"));
    }
}
