//! The encrypted way from a browser to a page of this server.
//!
//! Browsers decide what they accept, so the methods are the usual ones: TLS 1.3
//! only, with a key exchange that withstands quantum computers if the browser knows
//! it. The certificate does not, no authority issues such ones for browsers yet.

use std::io::{self, Read, Write};

use openssl::error::ErrorStack;
use openssl::pkey::PKey;
use openssl::ssl::{
    Ssl, SslContext, SslMethod, SslOptions, SslSessionCacheMode, SslStream, SslVersion,
};
use openssl::x509::X509;
use qf_types::{ErrorCode, Failure, OrFail};

/// Hybrid first. The others are for browsers that do not know it.
const EXCHANGE: &str = "X25519MLKEM768:X25519:P-256";

/// A certificate with its private key, ready to receive browsers.
pub struct PageKey(SslContext);

/// A line to one browser. What goes through it is encrypted.
pub struct PageLine<S: Read + Write>(SslStream<S>);

impl PageKey {
    /// Reads both in PEM form.
    ///
    /// # Errors
    ///
    /// `Invalid` if they are damaged or do not belong together.
    pub fn new(certificate: &str, key: &str) -> Result<Self, Failure> {
        let read = || -> Result<SslContext, ErrorStack> {
            let mut context = SslContext::builder(SslMethod::tls_server())?;
            context.set_min_proto_version(Some(SslVersion::TLS1_3))?;
            context.set_groups_list(EXCHANGE)?;
            context.set_options(SslOptions::NO_TICKET | SslOptions::NO_COMPRESSION);
            context.set_num_tickets(0)?;
            context.set_session_cache_mode(SslSessionCacheMode::OFF);
            for (place, one) in X509::stack_from_pem(certificate.as_bytes())?
                .into_iter()
                .enumerate()
            {
                if place == 0 {
                    context.set_certificate(&one)?;
                } else {
                    context.add_extra_chain_cert(one)?;
                }
            }
            let key = PKey::private_key_from_pem_callback(key.as_bytes(), |_| Ok(0))?;
            context.set_private_key(&key)?;
            context.check_private_key()?;
            Ok(context.build())
        };
        let context = read().or_fail(ErrorCode::Invalid, "certificate of the page")?;
        Ok(Self(context))
    }

    /// Proves the name to a browser that has just connected, and agrees on keys.
    ///
    /// # Errors
    ///
    /// Fails if the other side is no browser, or stays silent for too long.
    pub fn receive<S: Read + Write>(&self, stream: S) -> Result<PageLine<S>, Failure> {
        let what = "no protected line to the browser";
        let mut line = Ssl::new(&self.0)
            .and_then(|ssl| SslStream::new(ssl, stream))
            .or_fail(ErrorCode::Unavailable, what)?;
        line.accept().or_fail(ErrorCode::Denied, what)?;
        Ok(PageLine(line))
    }
}

impl<S: Read + Write> PageLine<S> {
    /// What lies beneath it.
    pub fn below(&mut self) -> &mut S {
        self.0.get_mut()
    }
}

impl<S: Read + Write> Read for PageLine<S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl<S: Read + Write> Write for PageLine<S> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl<S: Read + Write> Drop for PageLine<S> {
    fn drop(&mut self) {
        // Says that the answer is complete and was not cut off.
        let _ = self.0.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use openssl::asn1::Asn1Time;
    use openssl::hash::MessageDigest;
    use openssl::ssl::SslVerifyMode;
    use openssl::x509::X509NameBuilder;

    use super::*;
    use crate::WebKey;

    fn pair() -> (String, String) {
        let pem = WebKey::generate().unwrap().to_pem().unwrap();
        let key = PKey::private_key_from_pem(&pem).unwrap();
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_text("CN", "qf.example.org").unwrap();
        let name = name.build();
        let mut made = X509::builder().unwrap();
        made.set_version(2).unwrap();
        made.set_subject_name(&name).unwrap();
        made.set_issuer_name(&name).unwrap();
        made.set_not_before(&Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        made.set_not_after(&Asn1Time::days_from_now(1).unwrap())
            .unwrap();
        made.set_pubkey(&key).unwrap();
        made.sign(&key, MessageDigest::sha256()).unwrap();
        let certificate = made.build().to_pem().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (text(certificate), text(pem))
    }

    #[test]
    fn a_browser_gets_a_complete_answer() {
        let (certificate, key) = pair();
        let page = PageKey::new(&certificate, &key).unwrap();
        let (here, there) = UnixStream::pair().unwrap();
        let answering = std::thread::spawn(move || {
            let mut line = page.receive(there).unwrap();
            let mut question = [0; 8];
            line.read_exact(&mut question).unwrap();
            line.write_all(&question).unwrap();
        });
        let mut context = SslContext::builder(SslMethod::tls_client()).unwrap();
        context.set_verify(SslVerifyMode::NONE);
        let ssl = Ssl::new(&context.build()).unwrap();
        let mut browser = SslStream::new(ssl, here).unwrap();
        browser.connect().unwrap();
        assert_eq!(browser.ssl().version_str(), "TLSv1.3");
        browser.write_all(b"question").unwrap();
        let mut answer = String::new();
        browser.read_to_string(&mut answer).unwrap();
        assert_eq!(answer, "question");
        answering.join().unwrap();
    }

    #[test]
    fn a_foreign_key_is_noticed() {
        let ((certificate, _), (_, key)) = (pair(), pair());
        assert!(PageKey::new(&certificate, &key).is_err());
        assert!(PageKey::new("", &key).is_err());
    }
}
