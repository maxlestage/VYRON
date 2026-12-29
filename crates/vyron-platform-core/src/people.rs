//! Who, with whom, and on what: the names a server gives when several people
//! work together.

use std::fmt;
use std::str::FromStr;

/// The names of one kind: 128 bits drawn at random, written as a letter, a
/// dash and 32 hexadecimal digits.
macro_rules! name {
    ($(#[$about:meta])* $name:ident, $letter:literal) => {
        $(#[$about])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name([u8; 16]);

        impl $name {
            /// A new one, that nothing else has.
            pub fn random() -> std::io::Result<$name> {
                let mut bytes = [0; 16];
                getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
                Ok($name(bytes))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!($letter, "-"))?;
                self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({self})", stringify!($name))
            }
        }

        impl FromStr for $name {
            type Err = crate::NotAnId;

            /// Only as it is written: one of another kind is not one.
            fn from_str(text: &str) -> Result<$name, crate::NotAnId> {
                let text = text.strip_prefix(concat!($letter, "-"));
                text.and_then(digits).map($name).ok_or(crate::NotAnId)
            }
        }

        impl TryFrom<String> for $name {
            type Error = crate::NotAnId;

            fn try_from(text: String) -> Result<$name, crate::NotAnId> {
                text.parse()
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> String {
                name.to_string()
            }
        }
    };
}

fn digits(text: &str) -> Option<[u8; 16]> {
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let digits: Vec<u8> = text.bytes().map(digit).collect::<Option<_>>()?;
    let mut bytes = [0; 16];
    if digits.len() != 32 {
        return None;
    }
    for (byte, two) in bytes.iter_mut().zip(digits.chunks(2)) {
        *byte = two[0] * 16 + two[1];
    }
    Some(bytes)
}

name!(
    /// A person, on a server. It says nothing of them, does not change when
    /// their name does, and gives no right.
    PersonId,
    "p"
);
name!(
    /// A workflow that a worker of a team runs.
    JobId,
    "j"
);
name!(
    /// One of the computers of a person.
    DeviceId,
    "d"
);
name!(
    /// A team.
    TeamId,
    "t"
);
name!(
    /// What a team works on together: a project, as its server knows it.
    WorkspaceId,
    "w"
);
name!(
    /// A server, so that what is signed for one is worth nothing on another.
    ServerId,
    "s"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_alone_and_read_only_as_it_is_written() {
        let one = PersonId::random().unwrap();
        assert_ne!(one, PersonId::random().unwrap());
        let text = one.to_string();
        assert_eq!((text.len(), &text[..2]), (34, "p-"));
        assert_eq!(text.parse(), Ok(one));
        // One of another kind has the same digits, and is not one.
        assert!(text.parse::<TeamId>().is_err());
        let upper = format!("p-{}", text[2..].to_uppercase());
        for bad in [
            "",
            "p-",
            &text[2..],
            &upper,
            &format!("{text}0"),
            "p-../../../x",
        ] {
            assert!(bad.parse::<PersonId>().is_err(), "{bad}");
        }
    }
}
