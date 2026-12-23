use std::time::{SystemTime, UNIX_EPOCH};

use bia_core::ids::UtcMs;

pub fn now() -> UtcMs {
    utc_ms_of(SystemTime::now())
}

pub fn utc_ms_of(time: SystemTime) -> UtcMs {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    UtcMs(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system_time_ms() -> i64 {
        i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    }

    fn now_between_two_system_time_reads() -> (i64, UtcMs, i64) {
        let before = system_time_ms();
        let at = now();
        (before, at, system_time_ms())
    }

    #[test]
    fn now_is_the_system_time_in_unix_milliseconds() {
        let (before, at, after) = now_between_two_system_time_reads();
        assert!(before <= at.0 && at.0 <= after);
    }

    #[test]
    fn a_system_time_converts_to_unix_milliseconds() {
        assert_eq!(
            utc_ms_of(UNIX_EPOCH + std::time::Duration::from_millis(1_500)),
            UtcMs(1_500)
        );
    }
}
