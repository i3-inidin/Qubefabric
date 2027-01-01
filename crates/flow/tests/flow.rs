//! Two complete endpoints without a Cube around them. A TCP server on this
//! computer takes the place of the application.
#![allow(clippy::unwrap_used)] // Helpers here are used by tests only.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qf_capability::{Connection, Grant, LIFETIME, Pass, Passport, Sheet};
use qf_crypto::{ChannelKey, SigningKey, Step, digest};
use qf_flow::greeting::{Refusal, call, receive};
use qf_flow::{
    Amount, Book, Caller, Direction, Door, Opening, PER_SERVICE, Rights, Stop, carry, dial,
};
use qf_identity::{Binding, Domain, Identity, Issuer, Request};
use qf_types::{ErrorCode, Failure, Generation, Id};

const NOW: u64 = 1000;

struct Server {
    folder: PathBuf,
    issuer: Issuer,
    authority: SigningKey,
    domain: Domain,
}

/// One run with its endpoint.
struct Endpoint {
    identity: Identity,
    run: SigningKey,
    key: ChannelKey,
    book: Arc<Book>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Server {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("qf-flow-{name}-{}", std::process::id()));
        let issuer = Issuer::open(&folder).unwrap();
        Self {
            folder,
            issuer,
            authority: SigningKey::generate().unwrap(),
            domain: Domain {
                host: name.to_owned(),
                epoch: 1,
                boot: "boot".to_owned(),
            },
        }
    }

    fn endpoint(&self, service: &str, rules: &[Connection]) -> Endpoint {
        let run = SigningKey::generate().unwrap();
        let binding = Binding {
            domain: self.domain.clone(),
            service: Id::parse(service).unwrap(),
            instance: format!("run of {service}"),
            generation: Generation::new(1),
            image: digest(b"image"),
        };
        let request = Request::new(binding, &run).unwrap();
        let endpoint = Endpoint {
            identity: self.issuer.issue(request, &self.domain).unwrap(),
            run,
            key: ChannelKey::generate().unwrap(),
            book: Arc::new(Book::default()),
        };
        self.renew(&endpoint, rules).unwrap();
        endpoint
    }

    fn grant(&self, rule: &Connection, endpoint: &Endpoint) -> Grant {
        let identity = endpoint.identity.digest().to_string();
        Grant::sign(rule, &identity, 1, NOW, &self.authority).unwrap()
    }

    fn renew(&self, endpoint: &Endpoint, rules: &[Connection]) -> Result<usize, Failure> {
        let own = &endpoint.identity.binding().service;
        let outgoing = rules.iter().filter(|rule| rule.from == *own);
        let grants = outgoing.map(|rule| self.grant(rule, endpoint)).collect();
        let incoming = rules.iter().filter(|rule| rule.to == *own).cloned();
        self.renew_with(endpoint, grants, incoming.collect(), 1)
    }

    fn renew_with(
        &self,
        endpoint: &Endpoint,
        outgoing: Vec<Grant>,
        incoming: Vec<Connection>,
        epoch: u64,
    ) -> Result<usize, Failure> {
        let key = endpoint.key.public();
        let passport = self.passport(endpoint, outgoing, incoming, epoch);
        endpoint
            .book
            .renew(Rights::read(passport, key, NOW)?, Door::default(), NOW)
    }

    fn passport(
        &self,
        endpoint: &Endpoint,
        outgoing: Vec<Grant>,
        incoming: Vec<Connection>,
        epoch: u64,
    ) -> Passport {
        let key = endpoint.key.public();
        let pem = |key: &qf_crypto::PublicKey| String::from_utf8(key.to_pem().unwrap()).unwrap();
        Passport {
            pass: Pass::new(&endpoint.identity, &endpoint.run, key, NOW).unwrap(),
            issuer: pem(self.issuer.public()),
            sheet: Sheet {
                host: self.domain.host.clone(),
                epoch,
                authority: pem(&self.authority.public().unwrap()),
                revision: 1,
                until: NOW + LIFETIME,
                outgoing,
                incoming,
                exits: Vec::new(),
                entries: Vec::new(),
            },
        }
    }
}

/// Puts a door in force for the only connection in `rules`.
fn shut(server: &Server, endpoint: &Endpoint, rules: &[Connection], door: Door) -> usize {
    let key = endpoint.key.public();
    let passport = server.passport(endpoint, Vec::new(), rules.to_vec(), 1);
    let rights = Rights::read(passport, key, NOW).unwrap();
    endpoint.book.renew(rights, door, NOW).unwrap()
}

fn rule(from: &str, to: &str, port: u16) -> Connection {
    Connection::parse(from, to, &port.to_string()).unwrap()
}

fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let there = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    (listener.accept().unwrap().0, there)
}

type End = JoinHandle<(Amount, Result<(), Failure>)>;
type Opened = Result<(TcpStream, End), Failure>;

/// Opens a connection as the endpoint of `from` does. Returns the side of the
/// application.
fn open(from: &Endpoint, connection: &Connection, socket: UnixStream) -> Opened {
    let stop = Arc::new(Stop::new()?);
    let ticket = from.book.enter(connection, Direction::Out, &stop, NOW)?;
    let rights = from.book.rights(NOW)?;
    let (channel, _) = call(socket, &from.key, &rights, connection, &stop, NOW)?;
    let (inner, app) = pair();
    let end = thread::spawn(move || {
        let result = carry(inner, channel, &stop);
        drop(ticket);
        result
    });
    Ok((app, end))
}

/// Accepts one connection as the endpoint of `to` does.
fn accept(to: &Endpoint, socket: UnixStream, port: u16) -> Result<End, Refusal> {
    let guest = receive(socket, &to.key, &to.book, NOW)?;
    let from = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 2), 0);
    let app = dial(
        from,
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        guest.stop(),
    )
    .unwrap();
    Ok(thread::spawn(move || {
        let (channel, ticket, stop) = guest.welcome().unwrap();
        let result = carry(app, channel, &stop);
        drop(ticket);
        result
    }))
}

/// Lets two endpoints meet.
fn meet(from: &Endpoint, to: &Endpoint, connection: &Connection) -> (Opened, Result<End, Refusal>) {
    let (here, there) = UnixStream::pair().unwrap();
    thread::scope(|scope| {
        let accepted = scope.spawn(|| accept(to, there, connection.port.number().get()));
        let opened = open(from, connection, here);
        (opened, accepted.join().unwrap())
    })
}

#[test]
fn data_flows_in_both_directions_and_each_ends_on_its_own() {
    let server = Server::new("data");
    let database = TcpListener::bind("127.0.0.1:0").unwrap();
    let wanted = rule("app", "db", database.local_addr().unwrap().port());
    let rules = [wanted.clone()];
    let (app, db) = (
        server.endpoint("app", &rules),
        server.endpoint("db", &rules),
    );
    let answering = thread::spawn(move || {
        let (mut stream, caller) = database.accept().unwrap();
        let mut question = Vec::new();
        stream.read_to_end(&mut question).unwrap();
        // The question has ended, the answer has not.
        stream.write_all(&question).unwrap();
        (caller, question.len())
    });
    let (opened, accepted) = meet(&app, &db, &wanted);
    let (mut stream, here) = opened.unwrap();
    let data: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
    let mut writer = stream.try_clone().unwrap();
    let sent = data.clone();
    let writing = thread::spawn(move || {
        writer.write_all(&sent).unwrap();
        writer.shutdown(std::net::Shutdown::Write).unwrap();
    });
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    writing.join().unwrap();
    assert!(answer == data, "{} of {} bytes", answer.len(), data.len());
    let (caller, count) = answering.join().unwrap();
    assert_eq!(count, data.len());
    let SocketAddr::V4(caller) = caller else {
        unreachable!("IPv4 was used");
    };
    assert_eq!(*caller.ip(), Ipv4Addr::new(127, 0, 0, 2));
    let (amount, result) = here.join().unwrap();
    result.unwrap();
    let size = data.len() as u64;
    assert_eq!((amount.sent, amount.received), (size, size));
    accepted.unwrap().join().unwrap().1.unwrap();
    assert!(app.book.is_empty() && db.book.is_empty());
}

#[test]
fn a_closed_door_lets_nobody_in_but_disturbs_nobody_inside() {
    let server = Server::new("door");
    let database = TcpListener::bind("127.0.0.1:0").unwrap();
    let wanted = rule("app", "db", database.local_addr().unwrap().port());
    let rules = [wanted.clone()];
    let (app, db) = (
        server.endpoint("app", &rules),
        server.endpoint("db", &rules),
    );
    let (opened, accepted) = meet(&app, &db, &wanted);
    let (mut stream, here) = opened.unwrap();
    let mut served = database.accept().unwrap().0;
    let closed = |cut| Door {
        opening: Opening::Nobody,
        cut,
        ..Door::default()
    };

    assert_eq!(shut(&server, &db, &rules, closed(Vec::new())), 0);
    stream.write_all(b"x").unwrap();
    served.read_exact(&mut [0]).unwrap();
    assert!(meet(&app, &db, &wanted).0.is_err());
    let callers = db.book.callers();
    let [Caller { from, numbers }] = callers.as_slice() else {
        unreachable!("one caller is there, not {callers:?}");
    };
    assert_eq!((from, numbers.len()), (&wanted.from, 1));
    // The caller itself is called by nobody.
    assert!(app.book.callers().is_empty());

    // Another number does not concern it, its own one does.
    assert_eq!(shut(&server, &db, &rules, closed(vec![numbers[0] + 1])), 0);
    assert_eq!(shut(&server, &db, &rules, closed(numbers.clone())), 1);
    assert!(db.book.callers().is_empty());
    assert!(here.join().unwrap().1.is_err());
    assert!(accepted.unwrap().join().unwrap().1.is_err());

    // Between Cubes it can stay open while it is closed to the internet.
    let inside = Door {
        opening: Opening::Inside,
        cut: Vec::new(),
        ..Door::default()
    };
    shut(&server, &db, &rules, inside);
    let (opened, accepted) = meet(&app, &db, &wanted);
    drop(opened.unwrap());
    drop(database.accept().unwrap());
    accepted.unwrap().join().unwrap().1.unwrap();
}

#[test]
fn withdrawal_ends_a_waiting_connection_on_either_side() {
    for side in ["caller", "called", "expired"] {
        let server = Server::new(side);
        let database = TcpListener::bind("127.0.0.1:0").unwrap();
        let wanted = rule("app", "db", database.local_addr().unwrap().port());
        let rules = [wanted.clone()];
        let (app, db) = (
            server.endpoint("app", &rules),
            server.endpoint("db", &rules),
        );
        let (opened, accepted) = meet(&app, &db, &wanted);
        let (mut stream, here) = opened.unwrap();
        let mut served = database.accept().unwrap().0;
        // A renewal alone does not disturb.
        assert_eq!(server.renew(&app, &rules).unwrap(), 0);
        stream.write_all(b"x").unwrap();
        served.read_exact(&mut [0]).unwrap();

        let began = Instant::now();
        let ended = match side {
            "caller" => server.renew(&app, &[]),
            "called" => server.renew(&db, &[]),
            _ => app.book.expire(NOW + LIFETIME),
        };
        assert_eq!(ended.unwrap(), 1, "{side}");
        for stream in [&mut stream, &mut served] {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let error = stream.read(&mut [0]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::ConnectionReset, "{side}");
        }
        assert!(began.elapsed() < Duration::from_secs(2), "{side}");
        assert!(here.join().unwrap().1.is_err());
        assert!(accepted.unwrap().join().unwrap().1.is_err());
        if side != "called" {
            assert!(meet(&app, &db, &wanted).0.is_err());
        }
    }
}

#[test]
fn whoever_has_no_permission_stays_out() {
    let server = Server::new("stranger");
    let wanted = rule("app", "db", 5432);
    let rules = [wanted.clone()];
    let (app, db) = (
        server.endpoint("app", &rules),
        server.endpoint("db", &rules),
    );
    let other = server.endpoint("other", &rules);
    let reason = |result: Result<End, Refusal>| result.map(|_| ()).unwrap_err().reason.code();

    // The own endpoint already says no: another service, direction or port.
    for (from, connection) in [
        (&other, rule("other", "db", 5432)),
        (&other, wanted.clone()),
        (&db, rule("db", "app", 5432)),
        (&app, rule("app", "db", 5433)),
    ] {
        let stop = Arc::new(Stop::new().unwrap());
        let entered = from.book.enter(&connection, Direction::Out, &stop, NOW);
        assert_eq!(entered.map(|_| ()).unwrap_err().code(), ErrorCode::Denied);
    }

    // The third Cube has taken over its own endpoint and stolen the grant.
    let stolen = serde_json::to_string(&server.grant(&wanted, &app)).unwrap();
    let stolen = stolen.replace("\"app\"", "\"other\"");
    let stolen: Grant = serde_json::from_str(&stolen).unwrap();
    server.renew_with(&other, vec![stolen], vec![], 1).unwrap();
    let (opened, refused) = meet(&other, &db, &rule("other", "db", 5432));
    assert_eq!(opened.map(|_| ()).unwrap_err().code(), ErrorCode::Denied);
    assert_eq!(reason(refused), ErrorCode::Denied);

    // Even a genuine grant does not help if the other side knows no such rule.
    let foreign = rule("other", "db", 5432);
    let genuine = server.grant(&foreign, &other);
    server.renew_with(&other, vec![genuine], vec![], 1).unwrap();
    let (opened, refused) = meet(&other, &db, &foreign);
    assert_eq!(opened.map(|_| ()).unwrap_err().code(), ErrorCode::Denied);
    assert_eq!(reason(refused), ErrorCode::Denied);
}

#[test]
fn an_impostor_cannot_answer_for_the_database() {
    let server = Server::new("impostor");
    let wanted = rule("app", "db", 5432);
    let app = server.endpoint("app", std::slice::from_ref(&wanted));
    let other = server.endpoint("other", &[]);
    let (here, there) = UnixStream::pair().unwrap();
    let mut channel = other.key.answer(there).unwrap();
    let pass = Pass::new(&other.identity, &other.run, other.key.public(), NOW).unwrap();
    // It welcomes everybody without looking, with the only pass it has.
    let welcome = format!("{{\"welcome\":{}}}", serde_json::to_string(&pass).unwrap());
    let impostor = thread::spawn(move || {
        until_done(|| channel.greet());
        let mut length = [0; 4];
        assert_eq!(until_done(|| channel.read(&mut length)), 4);
        let mut left = u32::from_be_bytes(length) as usize;
        while left > 0 {
            left -= until_done(|| channel.read(&mut vec![0; left]));
        }
        let mut answer = u32::try_from(welcome.len()).unwrap().to_be_bytes().to_vec();
        answer.extend(welcome.as_bytes());
        assert_eq!(until_done(|| channel.write(&answer)), answer.len());
        channel
    });
    let failure = open(&app, &wanted, here).map(|_| ()).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::Denied);
    assert_eq!(failure.to_string(), "other answered instead of db");
    drop(impostor.join().unwrap());
}

fn until_done(mut step: impl FnMut() -> Result<Step, Failure>) -> usize {
    loop {
        if let Step::Done(count) = step().unwrap() {
            return count;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_run_from_an_earlier_epoch_gets_no_rights() {
    let server = Server::new("epoch");
    let app = server.endpoint("app", &[]);
    let later = server.renew_with(&app, vec![], vec![], 2);
    assert_eq!(later.unwrap_err().code(), ErrorCode::Denied);
}

#[test]
fn one_service_cannot_use_up_all_places() {
    let server = Server::new("places");
    let rules = [rule("app", "db", 5432), rule("other", "db", 5432)];
    let db = server.endpoint("db", &rules);
    let stop = Arc::new(Stop::new().unwrap());
    let enter = |rule| db.book.enter(rule, Direction::In, &stop, NOW);
    let open: Vec<_> = (0..PER_SERVICE)
        .map(|_| enter(&rules[0]).unwrap())
        .collect();
    let refused = enter(&rules[0]).map(|_| ()).unwrap_err();
    assert_eq!(refused.code(), ErrorCode::Exhausted);
    assert!(enter(&rules[1]).is_ok());
    drop(open);
    assert!(enter(&rules[0]).is_ok());
}
