//! Which backups stay.

use std::collections::BTreeSet;

use qf_types::date;

const DAY: u64 = 24 * 60 * 60;

/// How many of them. A backup stays if one of the three rules keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    /// The latest ones.
    pub latest: usize,
    /// The last one of so many weeks.
    pub weeks: usize,
    /// The last one of so many months.
    pub months: usize,
}

impl Kept {
    /// Chooses among these times in seconds since 1970, the latest first.
    #[must_use]
    pub fn choose(self, begun: &[u64]) -> BTreeSet<u64> {
        // Something must be left in any case.
        let mut all: BTreeSet<u64> = begun.iter().copied().take(self.latest.max(1)).collect();
        // The first day of 1970 was a Thursday, and weeks begin on Monday.
        all.extend(last_of(begun, self.weeks, |at| (at / DAY + 3) / 7));
        all.extend(last_of(begun, self.months, |at| {
            date(at).chars().take(7).collect::<String>()
        }));
        all
    }
}

/// The last one of each period, for so many periods.
fn last_of<T: PartialEq>(begun: &[u64], periods: usize, period: impl Fn(u64) -> T) -> Vec<u64> {
    let mut kept = Vec::new();
    let mut before = None;
    for &at in begun {
        if kept.len() == periods {
            break;
        }
        let present = Some(period(at));
        if present != before {
            kept.push(at);
            before = present;
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rule_keeps_its_own() {
        // Every day at noon for 100 days until Sunday, 10 January 2027.
        let last = 1_799_582_400;
        let all: Vec<u64> = (0..100).map(|day| last - day * DAY).collect();
        let kept = |latest, weeks, months| {
            let kept = Kept {
                latest,
                weeks,
                months,
            };
            let kept = kept.choose(&all);
            let days = kept.iter().rev().map(|at| date(*at)[..10].to_owned());
            days.collect::<Vec<_>>()
        };
        assert_eq!(kept(0, 0, 0), ["2027-01-10"]);
        assert_eq!(kept(2, 0, 0), ["2027-01-10", "2027-01-09"]);
        assert_eq!(kept(1, 3, 0), ["2027-01-10", "2027-01-03", "2026-12-27"]);
        assert_eq!(kept(1, 0, 3), ["2027-01-10", "2026-12-31", "2026-11-30"]);
        assert_eq!(kept(1, 2, 2), ["2027-01-10", "2027-01-03", "2026-12-31"]);
    }
}
