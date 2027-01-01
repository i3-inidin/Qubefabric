//! Keeps the endpoint of one run working and its permissions fresh.
//!
//! If anything is unclear, the endpoint is ended. The kernel then closes all its
//! connections, and the Cube has none until a new endpoint has fresh
//! permissions.

use std::collections::VecDeque;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qf_capability::Port;
use qf_crypto::PublicKey;
use qf_flow::Names;
use qf_flow::link::{Event, Order};
use qf_protocol::{receive, send};
use qf_types::{ErrorCode, Failure, OrFail, date, printable};

use crate::admission::Papers;
use crate::door::door;
use crate::endpoint::{Endpoint, open_place};
use crate::gateway::note_problem;
use crate::log::Log;
use crate::network;
use crate::notice::Refusals;
use crate::post::{Kind, Post};
use crate::record::now;
use crate::refresh::{self, Refreshed, Wish};

/// How often permissions are renewed. They last five times as long.
const RENEWAL: Duration = Duration::from_secs(60);
/// How soon to try again if something is wrong.
const RETRY: Duration = Duration::from_secs(2);
/// How long the endpoint may take for an answer.
const PATIENCE: Duration = Duration::from_secs(5);

/// More messages have to wait. An endpoint that talks a lot only slows itself down.
const QUEUE: usize = 256;

/// Everything the keeper waits for.
pub(crate) enum News {
    /// The endpoint of this number says something.
    Event(u32, Event),
    /// The endpoint of this number is gone.
    Gone(u32),
    /// Somebody wants the permissions to be renewed and waits for the result.
    Renew(UnixStream, Wish),
    /// The run is over.
    End,
}

/// The thread that keeps the endpoint.
pub(crate) struct Keeper {
    news: SyncSender<News>,
    thread: JoinHandle<()>,
}

struct Work {
    post: Post,
    papers: Box<dyn Papers>,
    place: UnixListener,
    log: Log,
    /// Addresses the program may remember. They outlast a single endpoint.
    names: Names,
    endpoint: Option<(Endpoint, PublicKey)>,
    /// Number of the latest endpoint.
    number: u32,
    news: Receiver<News>,
    sender: SyncSender<News>,
    /// What arrived while waiting for something else.
    waiting: VecDeque<News>,
    /// The latest one that was written down.
    problem: Option<String>,
    /// Connections it was not allowed to open.
    refusals: Refusals,
    /// Whether single parcels (UDP) get to the endpoint.
    parcels: bool,
}

impl Keeper {
    /// Prepares the network of the Cube, if it is one, and starts the endpoint. On
    /// return it works with fresh permissions.
    ///
    /// # Errors
    ///
    /// Nothing of the endpoint is left then.
    pub(crate) fn start(post: Post, papers: Box<dyn Papers>) -> Result<Self, Failure> {
        let what = "cannot connect the Cube";
        let (sender, news) = sync_channel(QUEUE);
        // Open before the first permissions are fetched: a change from then on
        // finds somebody to tell.
        let requests = refresh::open(&post.service)?;
        let kind = post.kind;
        let log = match kind {
            Kind::Cube(..) => Log::open(&post.log),
            // Its log is about all Cubes and outlasts a single run.
            Kind::Gateway => Log::resume(&post.log),
        };
        let mut work = Work {
            names: Names::default(),
            papers,
            place: open_place(&post.service)?,
            log: log.or_fail(ErrorCode::Unavailable, what)?,
            post,
            endpoint: None,
            number: 0,
            news,
            sender: sender.clone(),
            waiting: VecDeque::new(),
            problem: None,
            refusals: Refusals::default(),
            parcels: false,
        };
        let requested = sender.clone();
        std::thread::spawn(move || {
            for stream in requests.incoming() {
                let Ok(stream) = stream else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                // Whoever says nothing gets the strict answer.
                let wish = receive(&stream, Some(PATIENCE)).unwrap_or(Wish::Change);
                if requested.send(News::Renew(stream, wish)).is_err() {
                    return;
                }
            }
        });
        let (ready, result) = sync_channel(1);
        // This thread stays in the network of the Cube, and the endpoint lives
        // no longer than the thread.
        let thread = std::thread::spawn(move || {
            let network = match kind {
                Kind::Cube(process, _) => network::enter(process).and_then(|()| network::prepare()),
                Kind::Gateway => Ok(()),
            };
            let started = network.and_then(|()| work.start());
            let failed = started.is_err();
            if ready.send(started).is_ok() && !failed {
                work.keep();
            }
            work.close();
        });
        let keeper = Self {
            news: sender,
            thread,
        };
        let gone = || Failure::new(ErrorCode::Unavailable, what);
        match result.recv().map_err(|_| gone()).and_then(|result| result) {
            Ok(()) => Ok(keeper),
            Err(failure) => {
                keeper.end();
                Err(failure)
            }
        }
    }

    /// Ends the endpoint. Data already on its way still arrives.
    pub(crate) fn end(self) {
        let _ = self.news.send(News::End);
        let _ = self.thread.join();
    }
}

impl Work {
    fn keep(&mut self) {
        let mut next = Instant::now() + RENEWAL;
        loop {
            let pause = match self.wait(next) {
                Some(News::End) => return,
                Some(News::Event(_, event)) => {
                    self.note(event);
                    continue;
                }
                Some(News::Gone(_)) => {
                    let text = "the endpoint has ended, all connections are gone";
                    self.give_up(&Failure::new(ErrorCode::Unavailable, text));
                    RETRY
                }
                Some(News::Renew(stream, wish)) => self.refresh(&stream, wish),
                None => self.routine(),
            };
            next = Instant::now() + pause;
        }
    }

    /// Does what is due every minute. Returns when to come back.
    fn routine(&mut self) -> Duration {
        let had_one = self.endpoint.is_some();
        let result = if had_one {
            self.renew().map(|_| ())
        } else {
            self.start()
        };
        let Err(failure) = result else {
            return RENEWAL;
        };
        let unknown = is_passing(&failure);
        if had_one && self.endpoint.is_some() && unknown {
            // Nobody could be asked. What was permitted lasts for a few more
            // minutes, then the endpoint itself puts an end to it.
            self.report(&failure);
        } else {
            self.give_up(&failure);
        }
        // A clear no will not change within seconds.
        if unknown { RETRY } else { RENEWAL }
    }

    /// Puts changed permissions in force and says how that went.
    fn refresh(&mut self, stream: &UnixStream, wish: Wish) -> Duration {
        let mut clear = true;
        let refreshed = match self.renew() {
            Ok(refreshed) => refreshed,
            Err(failure)
                if wish == Wish::Look && self.endpoint.is_some() && is_passing(&failure) =>
            {
                clear = false;
                Refreshed::Unclear(failure.to_string())
            }
            Err(failure) => {
                // Somebody has just changed something. Without knowing what,
                // nothing may continue.
                self.give_up(&failure);
                Refreshed::AllEnded(failure.to_string())
            }
        };
        let _ = send(stream, &refreshed);
        if self.endpoint.is_some() && clear {
            RENEWAL
        } else {
            RETRY
        }
    }

    /// Starts an endpoint and gives it its first permissions.
    fn start(&mut self) -> Result<(), Failure> {
        self.number += 1;
        let sender = self.sender.clone();
        let endpoint = Endpoint::start(&self.post, &self.place, self.number, sender)?;
        // From here on, leaving early ends it.
        let key = match self.answer(Instant::now() + PATIENCE)? {
            Event::Ready(key) => PublicKey::from_raw(&key)?,
            _ => return Err(unclear()),
        };
        self.endpoint = Some((endpoint, key));
        let renewed = self.renew();
        if renewed.is_err() {
            self.endpoint = None;
        }
        renewed.map(|_| ())
    }

    /// Fetches the current permissions and puts them in force.
    fn renew(&mut self) -> Result<Refreshed, Failure> {
        let Some((endpoint, key)) = &self.endpoint else {
            return Ok(Refreshed::nothing());
        };
        let passport = self.papers.passport(key)?;
        let sheet = &passport.sheet;
        let wanted = sheet.revision;
        let parcels = sheet.outgoing.iter();
        let parcels = parcels.map(|grant| grant.connection.port).any(Port::is_udp);
        let called = sheet.outgoing.iter().map(|grant| &grant.connection.to);
        let callers = sheet.incoming.iter().map(|connection| &connection.from);
        called
            .chain(callers)
            .for_each(|name| self.names.learn(name));
        let order = Order::Renew {
            names: self.names.clone(),
            passport: Box::new(passport),
            door: door(&self.post.service)?,
        };
        let mut trouble = None;
        if matches!(self.post.kind, Kind::Cube(..)) && parcels != self.parcels {
            match network::let_parcels(parcels) {
                Ok(()) => self.parcels = parcels,
                Err(failure) => trouble = Some(format!("UDP does not work: {failure}")),
            }
        }
        let deadline = Instant::now() + PATIENCE;
        let told = endpoint.tell(&order, deadline);
        let event = told.and_then(|()| self.answer(deadline));
        match event {
            Ok(Event::Renewed {
                revision,
                ended,
                mut problems,
                callers,
            }) if revision == wanted => {
                problems.extend(trouble);
                if problems.is_empty() {
                    self.solved();
                } else {
                    let text = problems.join(", ");
                    self.report(&Failure::new(ErrorCode::Unavailable, text));
                }
                Ok(Refreshed::InForce {
                    ended,
                    problems,
                    callers,
                })
            }
            Ok(Event::Rejected(reason)) => Err(Failure::new(ErrorCode::Denied, reason)),
            // Whatever it is doing, it does not do what it was told.
            _ => {
                self.endpoint = None;
                Err(unclear())
            }
        }
    }

    fn give_up(&mut self, reason: &Failure) {
        self.report(reason);
        self.endpoint = None;
    }

    /// Writes a problem down, but not again and again.
    fn report(&mut self, reason: &Failure) {
        let text = reason.to_string();
        if self.problem.as_ref() != Some(&text) {
            self.write(&format!("problem  {text}"));
            if matches!(self.post.kind, Kind::Gateway) {
                note_problem(Some(&text));
            }
            self.problem = Some(text);
        }
    }

    fn solved(&mut self) {
        self.problem = None;
        if matches!(self.post.kind, Kind::Gateway) {
            note_problem(None);
        }
    }

    /// Waits for the answer of the endpoint. Notes are written down meanwhile.
    fn answer(&mut self, deadline: Instant) -> Result<Event, Failure> {
        loop {
            match self.next(deadline) {
                Some(News::Event(_, note @ Event::Note(_))) => self.note(note),
                Some(News::Event(_, event)) => return Ok(event),
                Some(News::Gone(_)) | None => return Err(unclear()),
                Some(other) => self.waiting.push_back(other),
            }
        }
    }

    fn wait(&mut self, deadline: Instant) -> Option<News> {
        match self.waiting.pop_front() {
            None => self.next(deadline),
            news => news,
        }
    }

    /// The next message that is not from an earlier endpoint.
    fn next(&self, deadline: Instant) -> Option<News> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            // Also if there is more to read: nobody may talk past the deadline.
            if left.is_zero() {
                return None;
            }
            match self.news.recv_timeout(left) {
                Ok(News::Event(number, _) | News::Gone(number)) if number != self.number => {}
                Ok(news) => return Some(news),
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => return Some(News::End),
            }
        }
    }

    fn note(&mut self, event: Event) {
        if let Event::Note(text) = event {
            // The endpoint talks to strangers. Its words are not trusted.
            let line: String = printable(&text).replace('\n', " ");
            // What others try with this Cube says nothing about it.
            let own = line.strip_prefix("refused  ").is_some_and(|rest| {
                let rest = rest
                    .strip_prefix(self.post.service.as_str())
                    .unwrap_or(rest);
                rest.starts_with("a connection to ") || rest.starts_with(" -> ")
            });
            if own && matches!(self.post.kind, Kind::Cube(..)) {
                self.refusals.count(&self.post.service, now());
            }
            self.write(&line.chars().take(500).collect::<String>());
        }
    }

    fn write(&mut self, text: &str) {
        let line = format!("{} {text}\n", date(now()));
        // A full disk must not keep permissions from being renewed.
        let _ = self.log.write(line.as_bytes());
    }

    fn close(&mut self) {
        if let Some((endpoint, _)) = self.endpoint.take() {
            endpoint.finish();
            // What the endpoint said last.
            let deadline = Instant::now() + RETRY;
            while let Some(news) = self.next(deadline) {
                match news {
                    News::Event(_, event) => self.note(event),
                    News::Gone(_) => break,
                    News::Renew(..) | News::End => {}
                }
            }
        }
    }
}

/// Whether nobody could be asked, in contrast to a clear no.
const fn is_passing(failure: &Failure) -> bool {
    matches!(
        failure.code(),
        ErrorCode::Unavailable | ErrorCode::UnknownOutcome
    )
}

fn unclear() -> Failure {
    let text = "the endpoint does not answer as expected";
    Failure::new(ErrorCode::UnknownOutcome, text)
}
