//! The requests of an HTTP file (`.http`, `.rest`), as REST Client and the
//! IDEs of JetBrains write them: read from its text, and found again when
//! the text changes.

use vyron_editor::TextVersion;
/// The lines of the requests of a document, read again when it changes.
#[derive(Debug, Default)]
pub struct DocHttp {
    version: Option<TextVersion>,
    lines: Vec<usize>,
}

impl DocHttp {
    /// The lines of its requests.
    pub fn lines(&mut self, text: impl FnOnce() -> String, version: TextVersion) -> &[usize] {
        if self.version != Some(version) {
            self.lines = parse(&text()).requests.iter().map(|r| r.line).collect();
            self.version = Some(version);
        }
        &self.lines
    }
}

/// The methods a request line can start with.
pub const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE", "CONNECT",
];

/// A request, as written in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The first line of its block (from 0): after `###`, or the top.
    pub start: usize,
    /// The line of its method and address.
    pub line: usize,
    /// Its name: `# @name login`, or else what follows `###`.
    pub name: Option<String>,
    /// Its method.
    pub method: String,
    /// Its address, the lines `?a=1` and `&b=2` after it included.
    pub url: String,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// Its body, as written: maybe `< ./file.json`.
    pub body: String,
}

impl Request {
    /// The name its response is known by in `{{name.response…}}`: only
    /// `# @name`, or a title that is one word.
    pub fn handle(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| {
            !n.is_empty()
                && n.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        })
    }
}

/// A file of requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    /// Its variables: `@name = value`.
    pub variables: Vec<(String, String)>,
    /// Its requests, in order.
    pub requests: Vec<Request>,
}

impl File {
    /// The request of the block a line is in.
    pub fn at(&self, line: usize) -> Option<&Request> {
        self.requests.iter().rev().find(|r| r.start <= line)
    }

    /// The request named so.
    pub fn named(&self, name: &str) -> Option<&Request> {
        self.requests.iter().find(|r| r.handle() == Some(name))
    }
}

fn is_comment(line: &str) -> bool {
    line.starts_with('#') || line.starts_with("//")
}

/// `# @name login`, `// @name login`: the name.
fn name_tag(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix('#')
        .or_else(|| line.strip_prefix("//"))?
        .trim_start();
    let rest = rest.strip_prefix("@name")?;
    let name = rest.trim_start_matches([' ', '=']).trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// `@name = value`: the name and the value.
fn variable(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('@')?;
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(char::is_whitespace))
        .then(|| (name.to_owned(), value.trim().to_owned()))
}

/// The method and the address of a request line.
fn request_line(line: &str) -> (String, String) {
    let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let (method, mut url) = if METHODS.contains(&first) {
        (first.to_owned(), rest.trim())
    } else {
        ("GET".to_owned(), line)
    };
    // The version at the end is said by the client.
    if let Some((before, version)) = url.rsplit_once(' ')
        && version.starts_with("HTTP/")
    {
        url = before.trim_end();
    }
    (method, url.to_owned())
}

/// Reads a file of requests.
pub fn parse(text: &str) -> File {
    let mut file = File::default();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        // A block: from its `###` (or the top) to the next one.
        let start = i;
        let mut title = None;
        if let Some(rest) = lines[i].trim_start().strip_prefix("###") {
            let rest = rest.trim();
            if !rest.is_empty() {
                title = Some(rest.to_owned());
            }
            i += 1;
        }
        let end = (i..lines.len())
            .find(|&j| lines[j].trim_start().starts_with("###"))
            .unwrap_or(lines.len());
        let mut name = None;
        let mut j = i;
        // Before the request line: comments, names, variables.
        while j < end {
            let line = lines[j].trim();
            if line.is_empty() {
            } else if let Some(n) = name_tag(line) {
                name = Some(n);
            } else if is_comment(line) {
            } else if let Some(v) = variable(line) {
                file.variables.push(v);
            } else {
                break;
            }
            j += 1;
        }
        if j < end {
            let line = j;
            let (method, mut url) = request_line(lines[j].trim());
            j += 1;
            while j < end {
                let l = lines[j].trim();
                if l.starts_with('?') || l.starts_with('&') {
                    url.push_str(l);
                    j += 1;
                } else {
                    break;
                }
            }
            let mut headers = Vec::new();
            while j < end && !lines[j].trim().is_empty() {
                let l = lines[j].trim();
                if !is_comment(l)
                    && let Some((k, v)) = l.split_once(':')
                {
                    headers.push((k.trim().to_owned(), v.trim().to_owned()));
                }
                j += 1;
            }
            let body: Vec<&str> = lines[j.min(end)..end]
                .iter()
                .copied()
                .skip_while(|l| l.trim().is_empty())
                // A script of JetBrains, run on the response: not sent.
                .take_while(|l| !l.trim_start().starts_with("> {%"))
                .collect();
            let mut body = body.join("\n");
            body.truncate(body.trim_end().len());
            file.requests.push(Request {
                start,
                line,
                name: name.or(title),
                method,
                url,
                headers,
                body,
            });
        }
        i = end;
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "@host = localhost:8080
@base = {{host}}/api

### Log in
# @name login
POST {{base}}/login HTTP/1.1
Content-Type: application/json
# a comment among the headers

{
  \"user\": \"ada\"
}

### List
GET {{base}}/items
  ?page=2
  &size=10
Authorization: Bearer {{login.response.body.$.token}}

###
https://example.com/plain
";

    #[test]
    fn reads_requests_names_variables_and_bodies() {
        let f = parse(FILE);
        assert_eq!(f.variables.len(), 2);
        assert_eq!(f.requests.len(), 3);
        let login = &f.requests[0];
        assert_eq!(login.start, 3);
        assert_eq!(login.line, 5);
        assert_eq!(login.name.as_deref(), Some("login"));
        assert_eq!(login.method, "POST");
        assert_eq!(login.url, "{{base}}/login");
        assert_eq!(
            login.headers,
            vec![("Content-Type".into(), "application/json".into())]
        );
        assert_eq!(login.body, "{\n  \"user\": \"ada\"\n}");
        let list = &f.requests[1];
        assert_eq!(list.url, "{{base}}/items?page=2&size=10");
        assert_eq!(list.name.as_deref(), Some("List"));
        assert_eq!(list.handle(), Some("List"));
        assert!(list.body.is_empty());
        let plain = &f.requests[2];
        assert_eq!(
            (plain.method.as_str(), plain.url.as_str()),
            ("GET", "https://example.com/plain")
        );
        assert_eq!(f.at(0).map(|r| r.line), None, "above the first block");
        assert_eq!(f.at(4).map(|r| r.line), Some(5));
        assert_eq!(f.at(17).map(|r| r.line), Some(14));
        assert_eq!(f.named("login").map(|r| r.line), Some(5));
        assert_eq!(parse("").requests.len(), 0);
        assert_eq!(
            parse("GET /a\n\n> {% client.log(1) %}").requests[0].body,
            ""
        );
        assert_eq!(
            Request {
                name: Some("Two words".into()),
                ..f.requests[0].clone()
            }
            .handle(),
            None
        );
    }
}
