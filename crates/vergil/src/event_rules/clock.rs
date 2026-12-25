//! An `at` trigger's five clock fields (minute, hour, day of the month, month, day of the week), as a clock schedule
//! is usually written: a number, `*`, a range `a-b`, a list `a,b`, and a step `/n` on `*`, a range or a number (from
//! it to the field's end). Sunday is 0 or 7. No names for months or days. When both day fields are other than `*`,
//! a minute matches on either (the usual reading); when either starts with `*`, both must (behaviour from ONI RCON's
//! spec, `design/oni-rcon/07` §3, "At a time of day").

/// One field's bounds and its name, as a problem says it.
const FIELDS: [(u32, u32, &str); 5] = [(0, 59, "minute"), (0, 23, "hour"), (1, 31, "day of the month"), (1, 12, "month"), (0, 7, "day of the week")];

/// Five fields, parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    /// Each field's values as bits (bit n: value n).
    sets: [u64; 5],
    /// Whether the day of the month started with `*`.
    any_day: bool,
    /// Whether the day of the week did.
    any_weekday: bool,
    /// Whether the minute and the hour are fixed (neither starts with `*`): a time of day, which a clock change
    /// skipped is made up and one it repeats is said once, as cron does (a minute or hour with a star runs as the
    /// clock goes).
    fixed: bool,
}

/// A moment on the clock, in the rule's zone: what [`Clock::matches`] is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    /// 0-59.
    pub minute: u32,
    /// 0-23.
    pub hour: u32,
    /// 1-31.
    pub day: u32,
    /// 1-12.
    pub month: u32,
    /// 0 (Sunday) to 6.
    pub weekday: u32,
}

impl Clock {
    /// The fields as written, or what's wrong with them in words.
    pub fn parse(text: &str) -> Result<Clock, String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.len() != 5 {
            return Err(format!(
                "a clock is five fields (minute, hour, day of the month, month, day of the week), not {}",
                words.len()
            ));
        }
        let mut sets = [0u64; 5];
        for (index, word) in words.iter().enumerate() {
            let (low, high, name) = FIELDS[index];
            sets[index] = field(word, low, high).map_err(|why| format!("its {name} field `{word}`: {why}"))?;
        }
        // Sunday is 0 or 7
        if sets[4] & (1 << 7) != 0 {
            sets[4] = (sets[4] | 1) & !(1 << 7);
        }
        let fixed = !words[0].starts_with('*') && !words[1].starts_with('*');
        Ok(Clock { sets, any_day: words[2].starts_with('*'), any_weekday: words[4].starts_with('*'), fixed })
    }

    /// Whether the minute and the hour are fixed: a time of day (`30 1 * * *`), not every so often (`*/15 * * * *`,
    /// `0 * * * *`).
    pub fn fixed_time(&self) -> bool {
        self.fixed
    }

    /// Whether a minute matches.
    pub fn matches(&self, at: At) -> bool {
        let has = |index: usize, value: u32| value < 64 && self.sets[index] & (1 << value) != 0;
        if !has(0, at.minute) || !has(1, at.hour) || !has(3, at.month) {
            return false;
        }
        let (day, weekday) = (has(2, at.day), has(4, at.weekday));
        if self.any_day || self.any_weekday { day && weekday } else { day || weekday }
    }
}

/// The written form, tidied: the fields with one space between them.
pub fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One field's values as bits.
fn field(word: &str, low: u32, high: u32) -> Result<u64, String> {
    let mut bits = 0u64;
    for part in word.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => {
                let step: u32 = step.parse().map_err(|_| format!("`{step}` isn't a step"))?;
                if step == 0 || step > high - low + 1 {
                    return Err(format!("a step goes from 1 to {}", high - low + 1));
                }
                (range, step)
            }
            None => (part, 1),
        };
        let (from, to) = if range == "*" {
            (low, high)
        } else if let Some((a, b)) = range.split_once('-') {
            let (a, b) = (number(a, low, high)?, number(b, low, high)?);
            if a > b {
                return Err(format!("{a}-{b} runs backwards"));
            }
            (a, b)
        } else {
            let a = number(range, low, high)?;
            // A number with a step runs from it to the field's end
            (a, if step > 1 || part.contains('/') { high } else { a })
        };
        let mut value = from;
        while value <= to {
            bits |= 1 << value;
            value += step;
        }
    }
    Ok(bits)
}

fn number(text: &str, low: u32, high: u32) -> Result<u32, String> {
    let value: u32 = text.parse().map_err(|_| format!("`{text}` isn't a number"))?;
    if value < low || value > high {
        return Err(format!("{value} isn't from {low} to {high}"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: u32, hour: u32, day: u32, month: u32, weekday: u32) -> At {
        At { minute, hour, day, month, weekday }
    }

    #[test]
    fn five_fields_with_numbers_stars_ranges_lists_and_steps() {
        let friday_evening = Clock::parse("0 20 * * 5").unwrap();
        assert!(friday_evening.matches(at(0, 20, 4, 12, 5)));
        assert!(!friday_evening.matches(at(1, 20, 4, 12, 5)));
        assert!(!friday_evening.matches(at(0, 20, 5, 12, 6)));
        let quarter_hours = Clock::parse("*/15 * * * *").unwrap();
        for minute in [0, 15, 30, 45] {
            assert!(quarter_hours.matches(at(minute, 3, 1, 1, 0)));
        }
        assert!(!quarter_hours.matches(at(20, 3, 1, 1, 0)));
        let from_five = Clock::parse("5/20 * * * *").unwrap();
        assert!(from_five.matches(at(5, 0, 1, 1, 0)) && from_five.matches(at(25, 0, 1, 1, 0)) && from_five.matches(at(45, 0, 1, 1, 0)));
        assert!(!from_five.matches(at(0, 0, 1, 1, 0)));
        let evenings = Clock::parse("0,30 18-22 * * 1-5").unwrap();
        assert!(evenings.matches(at(30, 22, 3, 12, 3)) && !evenings.matches(at(30, 23, 3, 12, 3)) && !evenings.matches(at(0, 18, 6, 12, 6)));
        // A time of day, or every so often
        assert!(friday_evening.fixed_time() && evenings.fixed_time());
        assert!(!quarter_hours.fixed_time() && !Clock::parse("0 * * * *").unwrap().fixed_time() && !Clock::parse("*/5 3 * * *").unwrap().fixed_time());
    }

    #[test]
    fn sunday_is_0_or_7_and_the_day_fields_match_on_either_unless_one_is_a_star() {
        assert_eq!(Clock::parse("0 12 * * 7").unwrap(), Clock::parse("0 12 * * 0").unwrap());
        assert!(Clock::parse("0 12 * * 7").unwrap().matches(at(0, 12, 6, 12, 0)));
        // The 1st of the month or any Monday
        let either = Clock::parse("0 9 1 * 1").unwrap();
        assert!(either.matches(at(0, 9, 1, 12, 4)), "the 1st, a Thursday");
        assert!(either.matches(at(0, 9, 8, 12, 1)), "a Monday, the 8th");
        assert!(!either.matches(at(0, 9, 9, 12, 2)));
        // A star in one: both must hold
        let both = Clock::parse("0 9 */2 * 1").unwrap();
        assert!(both.matches(at(0, 9, 1, 12, 1)) && !both.matches(at(0, 9, 1, 12, 2)) && !both.matches(at(0, 9, 2, 12, 1)));
    }

    #[test]
    fn whats_wrong_is_said_with_the_field() {
        assert!(Clock::parse("0 20 * *").unwrap_err().contains("five fields"));
        assert!(Clock::parse("60 * * * *").unwrap_err().contains("minute field `60`: 60 isn't from 0 to 59"));
        assert!(Clock::parse("* 5-2 * * *").unwrap_err().contains("hour field `5-2`: 5-2 runs backwards"));
        assert!(Clock::parse("* * 0 * *").unwrap_err().contains("day of the month"));
        assert!(Clock::parse("*/0 * * * *").unwrap_err().contains("a step goes from 1 to 60"));
        assert!(Clock::parse("* * * jan *").unwrap_err().contains("`jan` isn't a number"));
        assert!(Clock::parse("* * * * 8").is_err());
        assert_eq!(tidy("  0   20 * *  5 "), "0 20 * * 5");
    }
}
