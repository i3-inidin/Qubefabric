//! Slows an endpoint down if its Cube may only use a part of the network.
//!
//! All connections share one limit for each direction.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// After a pause, so much may go at once.
const BURST: Duration = Duration::from_millis(100);

static PACE: OnceLock<Pace> = OnceLock::new();

struct Pace {
    /// Bytes per second.
    limit: u64,
    /// When everything that was carried so far would have been through.
    lanes: [Mutex<Instant>; 2],
}

/// From now on, this process carries so many bytes per second at most in each
/// direction. Only the first call counts.
pub fn limit_pace(bytes_per_second: u64) {
    let now = Instant::now();
    let pace = Pace {
        limit: bytes_per_second.max(1),
        lanes: [Mutex::new(now), Mutex::new(now)],
    };
    let _ = PACE.set(pace);
}

/// Notes what was carried. Returns when to go on, if that is later than now.
pub(crate) fn book(sent: u64, received: u64) -> Option<Instant> {
    PACE.get()?.book([sent, received], Instant::now())
}

impl Pace {
    fn book(&self, amounts: [u64; 2], now: Instant) -> Option<Instant> {
        let mut until = None;
        for (lane, amount) in self.lanes.iter().zip(amounts) {
            if amount == 0 {
                continue;
            }
            let time = Duration::from_micros(amount.saturating_mul(1_000_000) / self.limit);
            let mut free = lane.lock().unwrap_or_else(PoisonError::into_inner);
            *free = (*free).max(now.checked_sub(BURST).unwrap_or(now)) + time;
            until = until.max(Some(*free));
        }
        until.filter(|&until| until > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_shares_the_limit_of_a_direction() {
        let now = Instant::now() + Duration::from_secs(1);
        let pace = Pace {
            limit: 1000,
            lanes: [Mutex::new(now), Mutex::new(now)],
        };
        assert_eq!(pace.book([0, 0], now), None);
        let second = now + Duration::from_secs(1);
        assert_eq!(pace.book([1000, 0], now), Some(second));
        assert_eq!(
            pace.book([0, 500], now),
            Some(now + Duration::from_millis(500))
        );
        assert_eq!(
            pace.book([1000, 0], now),
            Some(second + Duration::from_secs(1))
        );
        // After a pause there is something to spare, but not for the whole pause.
        let later = now + Duration::from_secs(60);
        assert_eq!(pace.book([100, 0], later), None);
        assert!(pace.book([100, 0], later).is_some());
    }
}
