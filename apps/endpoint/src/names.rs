//! Answers the program's questions for names.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use qf_desk::{Crowd, Desk};
use qf_flow::dns::{self, Question};
use qf_types::{ErrorCode, quoted};

use crate::internet;

/// So many different unknown names are noted. Some programs ask for many.
const NOTED: usize = 64;
/// So many questions are answered at the same time.
const AT_ONCE: usize = 64;
/// How long a program may take between two questions over TCP.
const PATIENCE: Duration = Duration::from_secs(10);

/// Knows all names this Cube may know.
pub struct Names {
    desk: Arc<Desk>,
    noted: Mutex<HashSet<String>>,
}

impl Names {
    /// Nothing has been asked so far.
    pub fn new(desk: &Arc<Desk>) -> Arc<Self> {
        Arc::new(Self {
            desk: Arc::clone(desk),
            noted: Mutex::default(),
        })
    }

    /// Answers questions in single packets, forever.
    pub fn answer(self: &Arc<Self>, socket: UdpSocket) {
        let socket = Arc::new(socket);
        let crowd = Crowd::new(AT_ONCE, |()| AT_ONCE);
        let mut message = [0; dns::LIMIT];
        loop {
            let Ok((length, from)) = socket.recv_from(&mut message) else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            // Without a place there is no answer. The program asks again.
            let Some(seat) = crowd.enter(()) else {
                continue;
            };
            let (names, socket) = (Arc::clone(self), Arc::clone(&socket));
            let message = message[..length].to_vec();
            let _ = std::thread::Builder::new().spawn(move || {
                let reply = match dns::read(&message) {
                    None => return,
                    Some(Ok(question)) => question.fit(names.find(&question)),
                    Some(Err(reply)) => reply,
                };
                let _ = socket.send_to(&reply, from);
                drop(seat);
            });
        }
    }

    /// Answers questions over TCP until the program has no more. Used for long
    /// answers.
    pub fn converse(&self, mut app: TcpStream) -> std::io::Result<()> {
        app.set_read_timeout(Some(PATIENCE))?;
        app.set_write_timeout(Some(PATIENCE))?;
        loop {
            let mut length = [0; 2];
            app.read_exact(&mut length)?;
            let mut message = vec![0; usize::from(u16::from_be_bytes(length))];
            app.read_exact(&mut message)?;
            let reply = match dns::read(&message) {
                None => return Ok(()),
                Some(Ok(question)) => self.find(&question),
                Some(Err(reply)) => reply,
            };
            let length = u16::try_from(reply.len()).map_err(std::io::Error::other)?;
            app.write_all(&[&length.to_be_bytes()[..], &reply].concat())?;
        }
    }

    fn find(&self, question: &Question<'_>) -> Vec<u8> {
        let name = &question.name;
        if let Some(service) = self.desk.book.reachable(name) {
            let address = self.desk.names().address(&service);
            return address.map_or_else(|| question.unknown(), |own| question.address(own));
        }
        // A name without a dot is one of a Cube. Nobody outside gets to hear it.
        if !name.contains('.') || !internet::is_open(&self.desk) {
            self.note(name);
            return question.unknown();
        }
        if question.is_useless() {
            return question.nothing();
        }
        match internet::ask(&self.desk, question.plain()) {
            Ok(answer) => answer,
            Err(failure) if failure.code() == ErrorCode::Denied => {
                self.note(name);
                question.unknown()
            }
            Err(failure) => {
                let name = quoted(name);
                let text = format!("failed   the address of \"{name}\": {failure}");
                self.desk.refused(text);
                question.failed()
            }
        }
    }

    /// Tells an administrator why a program does not find something.
    fn note(&self, name: &str) {
        let mut noted = self.noted.lock().unwrap_or_else(PoisonError::into_inner);
        let name = quoted(name);
        if noted.len() < NOTED && noted.insert(name.clone()) {
            self.desk.note(format!(
                "unknown  the program asked for \"{name}\", which it may not reach"
            ));
        }
    }
}
