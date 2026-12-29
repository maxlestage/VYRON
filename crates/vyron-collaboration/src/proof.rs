//! What proves who asks: a signature made on the computer of the person.
//!
//! The key of a computer is made for one server, and stays in the keychain. To
//! join, and to open a session, the computer signs a text that names the
//! server and something the server just drew: what is signed for one server is
//! worth nothing on another, and what was signed once is worth nothing twice.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use vyron_platform_core::{DeviceId, ServerId};

/// The key of a computer: both halves, in base64. Nothing shows the first.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceKey {
    private: String,
    public: String,
}

impl std::fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeviceKey({})", self.public)
    }
}

impl DeviceKey {
    /// A new one.
    pub fn new() -> Result<DeviceKey, String> {
        let (private, public) = vyron_update::new_key()?;
        Ok(DeviceKey { private, public })
    }

    /// The one that was kept.
    pub fn read(private: &str) -> Result<DeviceKey, String> {
        let public = vyron_update::public_key(private)?;
        let private = private.to_owned();
        Ok(DeviceKey { private, public })
    }

    /// What is kept in the keychain, and goes nowhere else.
    pub fn secret(&self) -> &str {
        &self.private
    }

    /// The half the server is given.
    pub fn public(&self) -> &str {
        &self.public
    }

    /// Signs one of the texts of this module.
    pub fn sign(&self, text: &str) -> Result<String, String> {
        vyron_update::sign(text.as_bytes(), &self.private)
    }
}

/// Whether this text was signed by the computer that has this key.
pub fn is_signed(text: &str, signature: &str, public: &str) -> bool {
    vyron_update::verify(text.as_bytes(), signature, &[public])
}

/// What a computer signs to join: with it, the server knows that it has the key
/// it gives.
pub fn to_join(server: ServerId, invitation: &str, public: &str) -> String {
    format!("VYRON joins 1\n{server}\n{}\n{public}", print(invitation))
}

/// What it signs to open a session: `drawn` is what the server just drew.
pub fn to_open(server: ServerId, device: DeviceId, drawn: &str) -> String {
    format!("VYRON opens 1\n{server}\n{device}\n{drawn}")
}

/// Something nobody guesses: 256 bits, written for an address.
pub fn secret() -> std::io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The print of a secret: what a server keeps in place of it. The secrets of
/// this crate are drawn, and long: nobody finds one again from its print.
pub fn print(secret: &str) -> String {
    let print = Sha256::digest(secret.as_bytes());
    print.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_is_for_one_server_and_one_time() {
        let key = DeviceKey::new().unwrap();
        assert_eq!(DeviceKey::read(key.secret()).unwrap(), key);
        assert!(!format!("{key:?}").contains(key.secret()));
        let (here, there) = (ServerId::random().unwrap(), ServerId::random().unwrap());
        let device = DeviceId::random().unwrap();
        let signed = key.sign(&to_open(here, device, "drawn")).unwrap();
        let good = |text: &str| is_signed(text, &signed, key.public());
        assert!(good(&to_open(here, device, "drawn")));
        assert!(!good(&to_open(there, device, "drawn")));
        assert!(!good(&to_open(here, device, "drawn again")));
        assert!(!good(&to_open(here, DeviceId::random().unwrap(), "drawn")));
        // Joining and opening are two things.
        assert!(!good(&to_join(here, "drawn", key.public())));
        let other = DeviceKey::new().unwrap();
        let text = to_open(here, device, "drawn");
        assert!(!is_signed(&text, &signed, other.public()));
        for bad in ["", "AAAA", "not base64 !"] {
            assert!(!is_signed(&text, bad, key.public()));
            assert!(!is_signed(&text, &signed, bad));
        }
    }

    #[test]
    fn a_secret_is_long_and_its_print_does_not_say_it() {
        let one = secret().unwrap();
        assert_ne!(one, secret().unwrap());
        assert_eq!(one.len(), 43);
        assert_eq!(print(&one).len(), 64);
        assert!(!print(&one).contains(&one));
    }
}
