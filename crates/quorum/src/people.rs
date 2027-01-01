//! Whom an identity service lets in.

use qf_login::{AccountRecord, Group, Service};
use qf_types::{ErrorCode, Failure};

use crate::state::{Change, State};

fn refuse<T>(code: ErrorCode, text: String) -> Result<T, Failure> {
    Err(Failure::new(code, text))
}

fn same_person(one: &AccountRecord, other: &AccountRecord) -> bool {
    let name = |account: &AccountRecord| {
        let external = account.external.as_ref();
        external.map(|external| (external.issuer.clone(), external.subject.clone()))
    };
    name(one).is_some() && name(one) == name(other)
}

impl State {
    /// Changes who gets in through an identity service.
    pub(crate) fn change_people(&mut self, change: Change) -> Result<(), Failure> {
        match change {
            Change::SetService(service) => self.set_service(service.map(|service| *service)),
            Change::SetGroup(group) => self.set_group(group),
            Change::RemoveGroup(name) => self.remove_group(&name),
            Change::LetIn(account) => self.let_in(account),
            Change::SeeMember(account) => self.see_member(account),
            Change::Unlink(name) => self.unlink(&name),
            _ => Ok(()),
        }
    }

    fn set_service(&mut self, service: Option<Service>) -> Result<(), Failure> {
        let issuer = service.as_ref().map(|service| service.issuer.clone());
        // What another service has said says nothing about this one. Somebody else could
        // have the same name there.
        let fits = |account: &AccountRecord| {
            let external = account.external.as_ref();
            external.is_none_or(|external| Some(&external.issuer) == issuer.as_ref())
        };
        self.accounts
            .retain(|account| fits(account) || account.groups().is_none());
        for account in &mut self.accounts {
            if !fits(account) {
                account.external = None;
            }
        }
        self.service = service;
        self.expect_administrator()
    }

    fn service(&mut self) -> Result<&mut Service, Failure> {
        let missing = || Failure::new(ErrorCode::Invalid, "there is no identity service");
        self.service.as_mut().ok_or_else(missing)
    }

    fn set_group(&mut self, group: Group) -> Result<(), Failure> {
        group.check()?;
        let groups = &mut self.service()?.groups;
        if groups.contains(&group) {
            let text = format!("the group {} has exactly these roles already", group.name);
            return refuse(ErrorCode::Conflict, text);
        }
        groups.retain(|one| one.name != group.name);
        groups.push(group);
        groups.sort_by(|one, other| one.name.cmp(&other.name));
        Ok(())
    }

    fn remove_group(&mut self, name: &str) -> Result<(), Failure> {
        let groups = &mut self.service()?.groups;
        let count = groups.len();
        groups.retain(|one| one.name != name);
        if groups.len() == count {
            let text = format!("the group {name} is not let in anyway");
            return refuse(ErrorCode::Invalid, text);
        }
        let known: Vec<String> = groups.iter().map(|one| one.name.clone()).collect();
        // Whoever got in through this group alone is out.
        self.accounts.retain(|account| {
            let groups = account.groups();
            groups.is_none_or(|groups| groups.iter().any(|one| known.contains(one)))
        });
        Ok(())
    }

    /// The person gets an account of their own, or one that exists already.
    fn let_in(&mut self, new: AccountRecord) -> Result<(), Failure> {
        self.service()?;
        if self.accounts.iter().any(|one| same_person(one, &new)) {
            let text = "this person has an account already".to_owned();
            return refuse(ErrorCode::Conflict, text);
        }
        let mut accounts = self.accounts.iter_mut();
        let Some(present) = accounts.find(|one| one.name() == new.name()) else {
            self.accounts.push(new);
            return Ok(());
        };
        if present.external.is_some() || !new.roles.is_empty() {
            let text = format!("there is an account {} already", new.name());
            return refuse(ErrorCode::Conflict, text);
        }
        present.external = new.external;
        Ok(())
    }

    fn see_member(&mut self, new: AccountRecord) -> Result<(), Failure> {
        self.service()?;
        self.accounts
            .retain(|one| one.groups().is_none() || !same_person(one, &new));
        if new.groups().is_none_or(<[String]>::is_empty) {
            return Ok(());
        }
        let taken = |one: &AccountRecord| one.name() == new.name() || same_person(one, &new);
        if self.accounts.iter().any(taken) {
            let text = format!("there is an account {} already", new.name());
            return refuse(ErrorCode::Conflict, text);
        }
        self.accounts.push(new);
        Ok(())
    }

    fn unlink(&mut self, name: &str) -> Result<(), Failure> {
        let account = self.own_account(name)?;
        if account.external.take().is_none() {
            let text = format!("no identity service vouches for {name} anyway");
            return refuse(ErrorCode::Invalid, text);
        }
        Ok(())
    }

    /// An account whose owner was let in as a person. Everything about members of a
    /// group is decided where the group is kept.
    pub(crate) fn own_account(&mut self, name: &str) -> Result<&mut AccountRecord, Failure> {
        let account = self.account(name)?;
        if let Some(groups) = account.groups() {
            let text = format!(
                "{name} gets in through the group {}, so this is decided there",
                groups.join(", ")
            );
            return refuse(ErrorCode::Invalid, text);
        }
        Ok(account)
    }
}

#[cfg(test)]
mod tests {
    use qf_crypto::SigningKey;
    use qf_login::{ADMINISTERING, Account, External, USUAL_MINUTES};
    use qf_types::Id;

    use super::*;

    const ISSUER: &str = "https://id.example.org";

    fn service(issuer: &str) -> Change {
        Change::SetService(Some(Box::new(Service {
            issuer: issuer.to_owned(),
            authorize: format!("{issuer}/authorize"),
            token: format!("{issuer}/token"),
            client: "server".to_owned(),
            basic: false,
            scopes: "openid".to_owned(),
            claim: "groups".to_owned(),
            minutes: USUAL_MINUTES,
            dated: true,
            authority: String::new(),
            groups: Vec::new(),
        })))
    }

    fn person(name: &str, subject: &str, groups: Option<&[&str]>) -> AccountRecord {
        let external = External {
            issuer: ISSUER.to_owned(),
            subject: subject.to_owned(),
            groups: groups.map(|groups| groups.iter().map(|&one| one.to_owned()).collect()),
        };
        AccountRecord::outside(&Id::parse(name).unwrap(), external, Vec::new())
    }

    fn group(name: &str, roles: &[&str]) -> Change {
        Change::SetGroup(Group {
            name: name.to_owned(),
            roles: roles.iter().map(|&role| role.to_owned()).collect(),
        })
    }

    fn start() -> State {
        let admin = Account {
            name: Id::parse("admin").unwrap(),
            key: SigningKey::generate().unwrap().public().ok(),
            roles: vec![ADMINISTERING.to_owned()],
            passkeys: Vec::new(),
            external: None,
        };
        let state = State::default();
        let state = state.after(Change::StartOver(admin.to_record().unwrap()));
        state.unwrap().after(service(ISSUER)).unwrap()
    }

    fn names(state: &State) -> Vec<&str> {
        state.accounts.iter().map(AccountRecord::name).collect()
    }

    #[test]
    fn members_come_and_go_with_their_groups() {
        let state = start().after(group("operators", &["operation"])).unwrap();
        let state = state.after(group("watchers", &[])).unwrap();
        assert!(state.after(group("watchers", &[])).is_err());
        assert!(state.after(group("kings", &["accounts"])).is_err());
        let kim = |groups| Change::SeeMember(person("kim", "1", Some(groups)));
        let state = state.after(kim(&["operators"])).unwrap();
        let account = Account::from_record(&state.accounts[1], state.service.as_ref()).unwrap();
        assert_eq!(account.roles, ["operation"]);
        // Nothing about them can be changed here.
        assert!(
            state
                .after(Change::SetRoles("kim".to_owned(), vec![]))
                .is_err()
        );
        assert!(state.after(Change::Unlink("kim".to_owned())).is_err());
        let moved = state.after(kim(&["watchers"])).unwrap();
        let account = Account::from_record(&moved.accounts[1], moved.service.as_ref()).unwrap();
        assert!(account.roles.is_empty());
        assert_eq!(names(&moved.after(kim(&[])).unwrap()), ["admin"]);
        let closed = state.after(Change::RemoveGroup("operators".to_owned()));
        assert_eq!(names(&closed.unwrap()), ["admin"]);
        // Nobody takes over an account that exists by having the same name.
        let admin = Change::SeeMember(person("admin", "2", Some(&["operators"])));
        assert!(state.after(admin).is_err());
    }

    #[test]
    fn a_person_is_let_in_once() {
        let state = start();
        let state = state
            .after(Change::LetIn(person("admin", "1", None)))
            .unwrap();
        assert!(state.accounts[0].external.is_some());
        assert!(
            state
                .after(Change::LetIn(person("kim", "1", None)))
                .is_err()
        );
        assert!(
            state
                .after(Change::LetIn(person("admin", "2", None)))
                .is_err()
        );
        let state = state
            .after(Change::LetIn(person("kim", "2", None)))
            .unwrap();
        // The last one with a personal key has to stay.
        let roles = vec![ADMINISTERING.to_owned()];
        let state = state
            .after(Change::SetRoles("kim".to_owned(), roles))
            .unwrap();
        assert!(
            state
                .after(Change::RemoveAccount("admin".to_owned()))
                .is_err()
        );
        let unlinked = state.after(Change::Unlink("admin".to_owned())).unwrap();
        assert!(unlinked.after(Change::Unlink("admin".to_owned())).is_err());
    }

    #[test]
    fn another_service_begins_with_nobody() {
        let state = start().after(group("operators", &["operation"])).unwrap();
        let member = Change::SeeMember(person("kim", "1", Some(&["operators"])));
        let state = state.after(member).unwrap();
        let state = state
            .after(Change::LetIn(person("admin", "2", None)))
            .unwrap();
        let same = state.after(service(ISSUER)).unwrap();
        assert!(
            same.accounts
                .iter()
                .all(|one| one.external.is_some() || one.has_key())
        );
        for next in [
            service("https://other.example.org"),
            Change::SetService(None),
        ] {
            let next = state.after(next).unwrap();
            assert_eq!(names(&next), ["admin"]);
            assert_eq!(next.accounts[0].external, None);
        }
    }
}
