//! The one service an extension may talk to: the one its `extension.toml` says,
//! that the person read before installing it. VYRON makes the request, and puts
//! the key of the person in it: the extension never has it.
//!
//! Needs the permission `service`, a table `[service]` with its `address`, and
//! `extension_for!("1.6", run)`. Nothing leaves from a command that runs by
//! itself.
//!
//! ```ignore
//! match service::get("notes?last=10") {
//!     Ok(answer) if answer.is_good() => Reply::replace(answer.body),
//!     Ok(answer) => Reply::notify(format!("status {}", answer.status)),
//!     Err(why) => Reply::notify(why),
//! }
//! ```

// All of it is `inline`, as what keeps something is.

use super::{
    host,
    json::{Value, parse_object, write_string},
};

/// What the service answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// The status: 200 when all is well. A redirect is not followed: it is one
    /// more status.
    pub status: u16,
    /// What the text is, as the service says it: `application/json`.
    pub kind: String,
    /// The text.
    pub body: String,
}

impl Answer {
    /// Whether the service did what it was asked: a status from 200 to 299.
    #[inline]
    pub fn is_good(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Reads something: `path` is under the address of the service, with what
/// follows `?` if need be. An error is a text for the person.
#[inline]
pub fn get(path: &str) -> Result<Answer, String> {
    call("GET", path, None, None)
}

/// Sends a text, in JSON.
#[inline]
pub fn post(path: &str, json: &str) -> Result<Answer, String> {
    call("POST", path, Some(json), None)
}

/// Asks something else: `GET`, `HEAD`, `POST`, `PUT`, `PATCH` or `DELETE`, with
/// a text or none, and what it is when it is not JSON.
#[inline]
pub fn call(
    method: &str,
    path: &str,
    body: Option<&str>,
    kind: Option<&str>,
) -> Result<Answer, String> {
    let mut json = String::from("{");
    let all = [
        ("method", Some(method)),
        ("path", Some(path)),
        ("body", body),
        ("type", kind),
    ];
    for (name, text) in all {
        if let Some(text) = text {
            if json.len() > 1 {
                json.push(',');
            }
            write_string(&mut json, name);
            json.push(':');
            write_string(&mut json, text);
        }
    }
    json.push('}');
    let answer = host::service_call(&json).map_err(|why| match why {
        -1 => "the extension has no permission service".to_owned(),
        _ => "the request is too large".to_owned(),
    })?;
    read(&answer)
}

/// Reads what VYRON answers.
#[inline]
fn read(json: &str) -> Result<Answer, String> {
    let mut answer = Answer::default();
    for (name, value) in parse_object(json).unwrap_or_default() {
        let Value::String(text) = value else { continue };
        match name.as_str() {
            "error" => return Err(text),
            "status" => answer.status = text.parse().unwrap_or_default(),
            "type" => answer.kind = text,
            "body" => answer.body = text,
            _ => {}
        }
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_or_why_there_is_none() {
        let answer = read(r#"{"status":"404","type":"text/plain","body":"no\nnotes"}"#).unwrap();
        assert_eq!((answer.status, answer.is_good()), (404, false));
        assert_eq!(
            (answer.kind.as_str(), answer.body.as_str()),
            ("text/plain", "no\nnotes")
        );
        assert!(read(r#"{"status":"204"}"#).unwrap().is_good());
        assert_eq!(read(r#"{"error":"too late"}"#), Err("too late".into()));
        assert!(get("notes").unwrap_err().contains("service"));
    }
}
