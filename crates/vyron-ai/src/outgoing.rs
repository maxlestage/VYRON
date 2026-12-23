//! What may leave for a model.
//!
//! [`stream`](crate::stream) and [`embed`](crate::embed) take no text as it
//! is: only these values, that nothing makes but a mask. The mask itself is
//! in a layer above: one place alone, `vyron_agent::door`, gives it, and a
//! test of that crate reads the sources to keep it so.

use crate::Message;

/// A conversation, its secrets masked.
pub struct Outgoing(Vec<Message>);

impl Outgoing {
    /// The conversation, each of its messages as `mask` gives it back.
    pub fn masked_by(messages: Vec<Message>, mut mask: impl FnMut(&str) -> String) -> Outgoing {
        let masked = messages.into_iter().map(|m| Message {
            content: mask(&m.content),
            ..m
        });
        Outgoing(masked.collect())
    }

    /// The messages, as they are sent.
    pub fn messages(&self) -> &[Message] {
        &self.0
    }
}

/// Texts to become vectors, their secrets masked.
pub struct OutgoingTexts(Vec<String>);

impl OutgoingTexts {
    /// The texts, each as `mask` gives it back.
    pub fn masked_by(texts: &[String], mask: impl FnMut(&String) -> String) -> OutgoingTexts {
        OutgoingTexts(texts.iter().map(mask).collect())
    }

    /// The texts, as they are sent.
    pub fn texts(&self) -> &[String] {
        &self.0
    }
}
