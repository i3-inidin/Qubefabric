//! The encrypted channel between two endpoints: TLS 1.3 with one fixed set of
//! methods, all of which withstand quantum computers.
//!
//! Both sides prove that they own their key. **Whose** key that is, the channel
//! does not know: its certificates are mere containers that nobody has to trust.
//! The caller must check [`Channel::peer`] before any data flows.
//!
//! Sessions are never resumed and nothing is sent before the proof is complete,
//! so no channel can profit from an earlier one.

use std::os::unix::net::UnixStream;

use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::error::ErrorStack;
use openssl::hash::MessageDigest;
use openssl::ssl::{
    Error, ErrorCode as Reason, Ssl, SslContext, SslMethod, SslMode, SslOptions,
    SslSessionCacheMode, SslStream, SslVerifyMode, SslVersion,
};
use openssl::x509::{X509, X509NameBuilder};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::{PublicKey, SigningKey};

/// Hybrid key exchange: secure as long as one of its two parts is.
const EXCHANGE: &str = "X25519MLKEM768";
const SIGNATURE: &str = "mldsa65";
const CIPHER: &str = "TLS_AES_256_GCM_SHA384";
const VERSION: &str = "TLSv1.3";

/// The key of an endpoint. It is used for channels only.
pub struct ChannelKey {
    public: PublicKey,
    context: SslContext,
}

/// An encrypted channel over a socket that never blocks.
pub struct Channel {
    stream: SslStream<UnixStream>,
    accepting: bool,
}

/// What an attempt on a channel came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Done, with this number of bytes.
    Done(usize),
    /// The other side has said that it sends nothing more.
    End,
    /// Try again once the socket can be read.
    NeedsInput,
    /// Try again once the socket can be written to.
    NeedsRoom,
}

impl ChannelKey {
    /// Creates a new key.
    ///
    /// # Errors
    ///
    /// Fails if the library lacks one of the methods. There is no substitute.
    pub fn generate() -> Result<Self, Failure> {
        let key = SigningKey::generate()?;
        let context = context(&key).or_fail(ErrorCode::Unavailable, "cannot protect channels")?;
        Ok(Self {
            public: key.public()?,
            context,
        })
    }

    /// The part others may know.
    #[must_use]
    pub const fn public(&self) -> &PublicKey {
        &self.public
    }

    /// Prepares the calling side of a channel. See [`Channel::greet`].
    ///
    /// # Errors
    ///
    /// Fails if the socket cannot be used.
    pub fn call(&self, socket: UnixStream) -> Result<Channel, Failure> {
        self.channel(socket, false)
    }

    /// Prepares the answering side of a channel. See [`Channel::greet`].
    ///
    /// # Errors
    ///
    /// Fails if the socket cannot be used.
    pub fn answer(&self, socket: UnixStream) -> Result<Channel, Failure> {
        self.channel(socket, true)
    }

    fn channel(&self, socket: UnixStream, accepting: bool) -> Result<Channel, Failure> {
        let what = "cannot open a channel";
        let open = socket.set_nonblocking(true);
        open.or_fail(ErrorCode::Unavailable, what)?;
        Ssl::new(&self.context)
            .and_then(|ssl| SslStream::new(ssl, socket))
            .map(|stream| Channel { stream, accepting })
            .or_fail(ErrorCode::Unavailable, what)
    }
}

impl Channel {
    /// Agrees on keys and lets both sides prove themselves. To be repeated until
    /// it is done.
    ///
    /// # Errors
    ///
    /// `Denied` if the other side cannot prove its key or offers other methods.
    pub fn greet(&mut self) -> Result<Step, Failure> {
        let result = if self.accepting {
            self.stream.accept()
        } else {
            self.stream.connect()
        };
        let step = step(result.map(|()| 0), "no protected channel")?;
        if matches!(step, Step::Done(_)) {
            let ssl = self.stream.ssl();
            let cipher = ssl.current_cipher().map(|cipher| cipher.name());
            if ssl.version_str() != VERSION || cipher != Some(CIPHER) {
                let text = "the channel does not use the required methods";
                return Err(Failure::new(ErrorCode::Denied, text));
            }
        }
        Ok(step)
    }

    /// The key the other side has proven to own, for this very channel.
    ///
    /// # Errors
    ///
    /// `MissingProof` before [`Channel::greet`] is done.
    pub fn peer(&self) -> Result<PublicKey, Failure> {
        let certificate = self.stream.ssl().peer_certificate();
        let key = certificate.and_then(|certificate| certificate.public_key().ok());
        key.and_then(|key| key.raw_public_key().ok())
            .and_then(|raw| PublicKey::from_raw(&raw).ok())
            .ok_or_else(|| {
                let text = "the other side has not proven a key";
                Failure::new(ErrorCode::MissingProof, text)
            })
    }

    /// Receives data.
    ///
    /// # Errors
    ///
    /// Fails if the channel was cut off or its data was changed.
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<Step, Failure> {
        step(self.stream.ssl_read(buffer), "channel")
    }

    /// Sends data, possibly only the first part of it.
    ///
    /// # Errors
    ///
    /// Fails if the channel was cut off.
    pub fn write(&mut self, data: &[u8]) -> Result<Step, Failure> {
        step(self.stream.ssl_write(data), "channel")
    }

    /// Says that nothing more will be sent. The other direction stays open.
    ///
    /// # Errors
    ///
    /// Fails if the channel was cut off.
    pub fn finish(&mut self) -> Result<Step, Failure> {
        step(self.stream.shutdown().map(|_| 0), "channel")
    }

    /// The socket, for waiting only.
    #[must_use]
    pub fn socket(&self) -> &UnixStream {
        self.stream.get_ref()
    }
}

fn step(result: Result<usize, Error>, what: &str) -> Result<Step, Failure> {
    match result {
        Ok(count) => Ok(Step::Done(count)),
        Err(error) => match error.code() {
            Reason::WANT_READ => Ok(Step::NeedsInput),
            Reason::WANT_WRITE => Ok(Step::NeedsRoom),
            Reason::ZERO_RETURN => Ok(Step::End),
            _ => Err(error).or_fail(ErrorCode::Denied, what),
        },
    }
}

fn context(key: &SigningKey) -> Result<SslContext, ErrorStack> {
    let certificate = certificate(key)?;
    let mut context = SslContext::builder(SslMethod::tls())?;
    context.set_min_proto_version(Some(SslVersion::TLS1_3))?;
    context.set_max_proto_version(Some(SslVersion::TLS1_3))?;
    context.set_groups_list(EXCHANGE)?;
    context.set_sigalgs_list(SIGNATURE)?;
    context.set_ciphersuites(CIPHER)?;
    context.set_options(SslOptions::NO_TICKET | SslOptions::NO_COMPRESSION);
    context.set_num_tickets(0)?;
    context.set_session_cache_mode(SslSessionCacheMode::OFF);
    context.set_mode(SslMode::ACCEPT_MOVING_WRITE_BUFFER | SslMode::ENABLE_PARTIAL_WRITE);
    context.set_certificate(&certificate)?;
    context.set_private_key(&key.0)?;
    // Both sides must show a certificate and prove its key. Who stands behind
    // the key is checked by the caller, see `Channel::peer`.
    let mode = SslVerifyMode::PEER | SslVerifyMode::FAIL_IF_NO_PEER_CERT;
    context.set_verify_callback(mode, |_, _| true);
    Ok(context.build())
}

/// Wraps the key in the form TLS expects. It says nothing about its owner.
fn certificate(key: &SigningKey) -> Result<X509, ErrorStack> {
    let mut name = X509NameBuilder::new()?;
    name.append_entry_by_text("CN", "qubefabric-endpoint")?;
    let name = name.build();
    let number = BigNum::from_u32(1)?.to_asn1_integer()?;
    let (start, end) = (Asn1Time::from_unix(0)?, Asn1Time::days_from_now(3650)?);
    let mut certificate = X509::builder()?;
    certificate.set_version(2)?;
    certificate.set_serial_number(&number)?;
    certificate.set_subject_name(&name)?;
    certificate.set_issuer_name(&name)?;
    certificate.set_not_before(&start)?;
    certificate.set_not_after(&end)?;
    certificate.set_pubkey(&key.0)?;
    // ML-DSA has no separate checksum method.
    certificate.sign(&key.0, MessageDigest::null())?;
    Ok(certificate.build())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lets both sides greet each other, as far as they get.
    fn meet(one: &ChannelKey, two: &ChannelKey) -> (Channel, Channel) {
        let (here, there) = UnixStream::pair().unwrap();
        let (mut here, mut there) = (one.call(here).unwrap(), two.answer(there).unwrap());
        let mut done = [false; 2];
        while done != [true; 2] {
            done[0] = done[0] || matches!(here.greet().unwrap(), Step::Done(_));
            done[1] = done[1] || matches!(there.greet().unwrap(), Step::Done(_));
        }
        (here, there)
    }

    #[test]
    fn both_sides_learn_the_key_of_the_other_and_data_arrives() {
        let (one, two) = (
            ChannelKey::generate().unwrap(),
            ChannelKey::generate().unwrap(),
        );
        let (mut here, mut there) = meet(&one, &two);
        assert_eq!(here.peer().unwrap().as_raw(), two.public().as_raw());
        assert_eq!(there.peer().unwrap().as_raw(), one.public().as_raw());
        assert_eq!(here.write(b"question").unwrap(), Step::Done(8));
        let mut buffer = [0; 100];
        assert_eq!(there.read(&mut buffer).unwrap(), Step::Done(8));
        assert_eq!(&buffer[..8], b"question");
        assert_eq!(there.read(&mut buffer).unwrap(), Step::NeedsInput);
        // One direction ends, the other one still works.
        assert!(matches!(here.finish().unwrap(), Step::Done(_)));
        assert_eq!(there.read(&mut buffer).unwrap(), Step::End);
        assert_eq!(there.write(b"answer").unwrap(), Step::Done(6));
        assert_eq!(here.read(&mut buffer).unwrap(), Step::Done(6));
    }

    #[test]
    fn a_cut_connection_is_not_taken_for_its_end() {
        let (one, two) = (
            ChannelKey::generate().unwrap(),
            ChannelKey::generate().unwrap(),
        );
        let (mut here, there) = meet(&one, &two);
        there
            .socket()
            .shutdown(std::net::Shutdown::Both)
            .unwrap();
        assert!(here.read(&mut [0; 10]).is_err());
    }

    #[test]
    fn whoever_shows_no_key_gets_no_channel() {
        let key = ChannelKey::generate().unwrap();
        let mut context = SslContext::builder(SslMethod::tls()).unwrap();
        context.set_verify(SslVerifyMode::NONE);
        let (here, there) = UnixStream::pair().unwrap();
        here.set_nonblocking(true).unwrap();
        let mut stranger =
            SslStream::new(Ssl::new(&context.build()).unwrap(), here).unwrap();
        let mut channel = key.answer(there).unwrap();
        let mut refused = false;
        for _ in 0..10 {
            let _ = stranger.connect();
            refused = refused || channel.greet().is_err();
        }
        assert!(refused && channel.peer().is_err());
    }
}
