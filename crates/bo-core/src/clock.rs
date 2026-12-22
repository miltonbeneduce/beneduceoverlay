//! Hearthstone log timestamps: local time of day without a date.

pub const DAY_MS: u32 = 86_400_000;

/// Reads the time of day from a log line such as `D 13:34:16.5876329 GameState...`.
pub fn line_clock_ms(line: &[u8]) -> Option<u32> {
    let clock = line.get(2..18)?;
    if clock[2] != b':' || clock[5] != b':' || clock[8] != b'.' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| {
        clock[range].iter().try_fold(0u32, |value, byte| {
            byte.is_ascii_digit()
                .then(|| value * 10 + u32::from(byte - b'0'))
        })
    };
    let (hours, minutes, seconds, millis) =
        (number(0..2)?, number(3..5)?, number(6..8)?, number(9..12)?);
    (hours < 24 && minutes < 60 && seconds < 60)
        .then_some(((hours * 60 + minutes) * 60 + seconds) * 1000 + millis)
}

/// Time from `start` to `now`, allowing for a match that runs past midnight.
pub fn elapsed_ms(start: u32, now: u32) -> u32 {
    (now % DAY_MS + DAY_MS - start % DAY_MS) % DAY_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_log_timestamps() {
        let line = b"D 13:34:16.5876329 GameState.DebugPrintPower() - CREATE_GAME";
        assert_eq!(line_clock_ms(line), Some(48_856_587));
        assert_eq!(line_clock_ms(b"D 13:34"), None);
        assert_eq!(line_clock_ms(b"not a log line at all"), None);
    }

    #[test]
    fn elapsed_wraps_at_midnight() {
        assert_eq!(elapsed_ms(1_000, 3_500), 2_500);
        assert_eq!(elapsed_ms(DAY_MS - 1_000, 500), 1_500);
    }
}
