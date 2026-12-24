//! Turning what the PC clock says into seconds since 1970. A pure rule,
//! tested on an ordinary computer.

/// `clock` holds the seven bytes of the PC clock: seconds, minutes, hours,
/// day, month, year (two digits), and its mode byte (register 0x0B).
pub fn seconds_since_1970(clock: [u8; 7]) -> u64 {
    let [second, minute, hour, day, month, year, mode] = clock;
    // The clock counts in decimal digits (two per byte) unless mode bit 2 is set.
    let number = |v: u8| {
        if mode & 4 == 0 {
            (v >> 4) as u64 * 10 + (v & 15) as u64
        } else {
            v as u64
        }
    };
    let mut hours = number(hour & 0x7F);
    if mode & 2 == 0 {
        // A 12-hour clock: the top bit of the hour means "afternoon".
        hours = hours % 12 + if hour & 0x80 != 0 { 12 } else { 0 };
    }
    let (year, month, day) = (
        2000 + number(year),
        number(month).clamp(1, 12),
        number(day).max(1),
    );
    // Days since 1970, counted in years that begin in March, so that the
    // leap day is the last day of a year.
    let march_year = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days =
        march_year * 365 + march_year / 4 - march_year / 100 + march_year / 400 + day_of_year
            - 719_468;
    ((days * 24 + hours) * 60 + number(minute)) * 60 + number(second)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGITS_24H: u8 = 2;
    const BINARY_24H: u8 = 6;

    #[test]
    fn known_dates() {
        // 2000-01-01 00:00:00
        assert_eq!(
            seconds_since_1970([0, 0, 0, 1, 1, 0, DIGITS_24H]),
            946_684_800
        );
        // 2026-12-24 17:21:09, the day this was written
        assert_eq!(
            seconds_since_1970([0x09, 0x21, 0x17, 0x24, 0x12, 0x26, DIGITS_24H]),
            1_798_132_869
        );
        // The same in binary numbers
        assert_eq!(
            seconds_since_1970([9, 21, 17, 24, 12, 26, BINARY_24H]),
            1_798_132_869
        );
        // Leap day 2024-02-29 12:00:00 and the day after
        assert_eq!(
            seconds_since_1970([0, 0, 0x12, 0x29, 0x02, 0x24, DIGITS_24H]),
            1_709_208_000
        );
        assert_eq!(
            seconds_since_1970([0, 0, 0x12, 0x01, 0x03, 0x24, DIGITS_24H]),
            1_709_294_400
        );
        // 2099-12-31 23:59:59
        assert_eq!(
            seconds_since_1970([0x59, 0x59, 0x23, 0x31, 0x12, 0x99, DIGITS_24H]),
            4_102_444_799
        );
    }

    #[test]
    fn twelve_hour_clock() {
        let at = |hour: u8| seconds_since_1970([0, 0, hour, 1, 1, 0, 0]) - 946_684_800;
        assert_eq!(at(0x12), 0); // 12 at night
        assert_eq!(at(0x01), 3600);
        assert_eq!(at(0x92), 12 * 3600); // 12 noon
        assert_eq!(at(0x81), 13 * 3600);
        assert_eq!(at(0x91), 23 * 3600);
    }

    #[test]
    fn rubbish_from_the_clock_never_panics() {
        for mode in [0, 2, 4, 6] {
            for v in [0u8, 0xFF, 0x99, 0x7F, 0x80] {
                let _ = seconds_since_1970([v, v, v, v, v, v, mode]);
            }
        }
    }
}
