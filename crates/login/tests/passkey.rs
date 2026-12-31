//! A device that behaves well, and what happens when it does not.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

use openssl::ec::{EcGroup, EcKey};
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::sha::sha256;
use openssl::sign::Signer;
use qf_crypto::Purpose;
use qf_login::Passkey;
use qf_protocol::{Assertion, ORIGIN, Registration};

struct Device(PKey<Private>);

impl Device {
    fn new() -> Self {
        let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap();
        Self(PKey::from_ec_key(EcKey::generate(&group).unwrap()).unwrap())
    }

    fn data(place: &str, flags: u8) -> Vec<u8> {
        [&sha256(place.as_bytes())[..], &[flags, 0, 0, 0, 1]].concat()
    }

    fn client(kind: &str, origin: &str, purpose: Purpose, content: &[u8]) -> Vec<u8> {
        let challenge = qf_crypto::bytes::web_text(&purpose.challenge(content));
        let text = format!(
            r#"{{"type":"{kind}","challenge":"{challenge}","origin":"{origin}","more":1}}"#
        );
        text.into_bytes()
    }

    fn register(&self, content: &[u8]) -> Passkey {
        let made = Registration {
            id: vec![1, 2, 3],
            key: self.0.public_key_to_der().unwrap(),
            authenticator_data: Self::data("localhost", 0b1101),
            client_data: Self::client("webauthn.create", ORIGIN, Purpose::Enrollment, content),
        };
        assert!(Passkey::register("laptop", &made, b"another code", None).is_err());
        Passkey::register("laptop", &made, content, Some("qf.example.org")).unwrap()
    }

    fn prove(&self, client: Vec<u8>, data: Vec<u8>) -> Assertion {
        let signed = [&data[..], &sha256(&client)].concat();
        let mut signer = Signer::new(MessageDigest::sha256(), &self.0).unwrap();
        Assertion {
            id: vec![1, 2, 3],
            signature: signer.sign_oneshot_to_vec(&signed).unwrap(),
            authenticator_data: data,
            client_data: client,
        }
    }
}

#[test]
fn only_a_complete_proof_for_this_very_content_counts() {
    let device = Device::new();
    let passkey = device.register(b"code");
    assert!(passkey.synced);
    let purpose = Purpose::Confirmation;
    let client = |kind, origin| Device::client(kind, origin, purpose, b"order");
    let good = client("webauthn.get", ORIGIN);
    let data = Device::data("localhost", 0b101);
    let verify = |proof: &Assertion| passkey.verify(purpose, b"order", proof);

    let proof = device.prove(good.clone(), data.clone());
    assert!(verify(&proof));
    assert!(!passkey.verify(purpose, b"other", &proof));
    assert!(!passkey.verify(Purpose::SignIn, b"order", &proof));

    for (what, client, data) in [
        (
            "another page",
            client("webauthn.get", "http://localhost:81"),
            data.clone(),
        ),
        (
            "a registration",
            client("webauthn.create", ORIGIN),
            data.clone(),
        ),
        (
            "another place",
            good.clone(),
            Device::data("example.org", 0b101),
        ),
        (
            "nobody recognized",
            good.clone(),
            Device::data("localhost", 0b001),
        ),
        ("cut off", good.clone(), data[..30].to_vec()),
    ] {
        assert!(!verify(&device.prove(client, data)), "{what}");
    }
    assert!(!verify(&Device::new().prove(good, data)), "another device");
}

#[test]
fn a_passkey_is_only_good_at_the_address_where_it_was_created() {
    let device = Device::new();
    let (name, origin) = ("qf.example.org", "https://qf.example.org:7443");
    let made = Registration {
        id: vec![1, 2, 3],
        key: device.0.public_key_to_der().unwrap(),
        authenticator_data: Device::data(name, 0b101),
        client_data: Device::client("webauthn.create", origin, Purpose::Enrollment, b"code"),
    };
    let register = |address| Passkey::register("laptop", &made, b"code", address);
    assert!(register(None).is_err());
    assert!(register(Some("other.example.org")).is_err());
    let passkey = register(Some(name)).unwrap();
    assert!(passkey.fits(Some(name)));
    assert!(!passkey.fits(Some("other.example.org")) && !passkey.fits(None));

    let purpose = Purpose::SignIn;
    let prove = |origin: &str, place| {
        let client = Device::client("webauthn.get", origin, purpose, b"challenge");
        device.prove(client, Device::data(place, 0b101))
    };
    assert!(passkey.verify(purpose, b"challenge", &prove(origin, name)));
    assert!(!passkey.verify(purpose, b"challenge", &prove(ORIGIN, "localhost")));
    assert!(!passkey.verify(
        purpose,
        b"challenge",
        &prove("https://qf.example.org", name)
    ));

    // It survives being stored, and so does one from before there were addresses.
    let stored = serde_json::to_string(&passkey).unwrap();
    assert_eq!(serde_json::from_str::<Passkey>(&stored).unwrap(), passkey);
    let home = serde_json::to_string(&Device::new().register(b"code")).unwrap();
    assert!(!home.contains("place"));
    assert!(serde_json::from_str::<Passkey>(&home).unwrap().fits(None));
}
