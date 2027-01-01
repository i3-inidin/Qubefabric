//! Roles that a person has activated for a limited time.
//!
//! Holding a role only means that it *can* be activated. An activation ends by
//! itself, with the session, or when the service restarts. A decision made while
//! the role was active remains valid afterwards.

use std::time::{Duration, Instant};

use qf_access::Role;
use qf_types::{ErrorCode, Failure};

/// Longest activation in minutes.
pub const LONGEST: u32 = 480;

/// The active roles of one session.
#[derive(Debug, Default)]
pub struct Activations(Vec<(Role, Instant)>);

impl Activations {
    /// Activates a role that the person holds. A repeated activation replaces
    /// the previous end.
    ///
    /// # Errors
    ///
    /// Fails for a role the person does not hold and for a useless duration.
    pub fn activate(&mut self, role: Role, held: &[Role], minutes: u32) -> Result<(), Failure> {
        if !held.contains(&role) {
            let text = format!(
                "this account does not hold the role {}. Whoever holds the role accounts can \
                 give it",
                role.name()
            );
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        if !(1..=LONGEST).contains(&minutes) {
            let text = format!("a role can be activated for 1 to {LONGEST} minutes");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        self.0.retain(|(active, _)| *active != role);
        let time = Duration::from_secs(u64::from(minutes) * 60);
        self.0.push((role, Instant::now() + time));
        Ok(())
    }

    /// Ends this role, or all of them.
    pub fn end(&mut self, role: Option<Role>) {
        self.0
            .retain(|(active, _)| role.is_some_and(|role| role != *active));
    }

    /// Roles that are active now and still held.
    #[must_use]
    pub fn active(&self, held: &[Role]) -> Vec<Role> {
        self.active_at(held, Instant::now())
    }

    /// Minutes until this role ends, rounded up. Nothing if it is not active.
    #[must_use]
    pub fn minutes_left(&self, role: Role) -> Option<u64> {
        let (_, end) = self.0.iter().find(|(active, _)| *active == role)?;
        let left = end.saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| left.as_secs().div_ceil(60).max(1))
    }

    fn active_at(&self, held: &[Role], now: Instant) -> Vec<Role> {
        self.0
            .iter()
            .filter(|(role, end)| *end > now && held.contains(role))
            .map(|(role, _)| *role)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_activation_ends_by_itself() {
        let mut roles = Activations::default();
        roles.activate(Role::Operation, &Role::ALL, 5).unwrap();
        let minute = |n: u64| Instant::now() + Duration::from_secs(n * 60);
        assert_eq!(roles.active_at(&Role::ALL, minute(4)), [Role::Operation]);
        assert!(roles.active_at(&Role::ALL, minute(6)).is_empty());
        assert_eq!(roles.minutes_left(Role::Operation), Some(5));
        assert_eq!(roles.minutes_left(Role::ForcedEnd), None);
        roles.activate(Role::Logs, &Role::ALL, 5).unwrap();
        roles.end(Some(Role::Operation));
        assert_eq!(roles.active(&Role::ALL), [Role::Logs]);
        roles.end(None);
        assert!(roles.active(&Role::ALL).is_empty());
    }

    #[test]
    fn only_held_roles_count() {
        let mut roles = Activations::default();
        assert!(
            roles
                .activate(Role::ForcedEnd, &[Role::Operation], 5)
                .is_err()
        );
        roles
            .activate(Role::Operation, &[Role::Operation], 5)
            .unwrap();
        // The role was taken away while it was active.
        assert!(roles.active(&[]).is_empty());
    }

    #[test]
    fn endless_and_empty_activations_are_refused() {
        let mut roles = Activations::default();
        for minutes in [0, LONGEST + 1] {
            assert!(
                roles
                    .activate(Role::Operation, &Role::ALL, minutes)
                    .is_err()
            );
        }
    }
}
