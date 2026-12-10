//! URL encoding and HTML form bodies.

use std::fmt::Write as _;

use super::{HttpError, Request, multipart};

/// A file submitted through an `<input type="file">`.
#[derive(Debug)]
pub struct UploadedFile {
    /// The form field name.
    pub field: String,
    /// The file name the browser reported (may be empty).
    pub filename: String,
    pub data: Vec<u8>,
}

/// A decoded form submission.
#[derive(Debug, Default)]
pub struct Form {
    fields: Vec<(String, String)>,
    files: Vec<UploadedFile>,
}

impl Form {
    pub fn from_request(req: &Request) -> Result<Self, HttpError> {
        let content_type = req.header("content-type").unwrap_or("");
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match mime.as_str() {
            "application/x-www-form-urlencoded" => {
                let body = std::str::from_utf8(&req.body)
                    .map_err(|_| HttpError::new(400, "form body is not valid UTF-8"))?;
                Ok(Self {
                    fields: parse_urlencoded(body),
                    files: Vec::new(),
                })
            }
            "multipart/form-data" => {
                let boundary = multipart::boundary(content_type)
                    .ok_or(HttpError::new(400, "multipart boundary missing"))?;
                let parts =
                    multipart::parse(&req.body, &boundary).map_err(|e| HttpError::new(400, e.0))?;
                let mut form = Self::default();
                for part in parts {
                    match part.filename {
                        Some(filename) => form.files.push(UploadedFile {
                            field: part.name,
                            filename,
                            data: part.data,
                        }),
                        None => form
                            .fields
                            .push((part.name, String::from_utf8_lossy(&part.data).into_owned())),
                    }
                }
                Ok(form)
            }
            _ => Err(HttpError::new(415, "expected a form submission")),
        }
    }

    /// The first value submitted for `name`, or `""`.
    pub fn text(&self, name: &str) -> &str {
        self.fields
            .iter()
            .find(|(n, _)| n == name)
            .map_or("", |(_, v)| v.as_str())
    }

    /// Every value submitted for `name`, in order.
    pub fn all(&self, name: &str) -> Vec<&str> {
        self.fields
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// True if a field with this name was submitted (e.g. a ticked checkbox).
    pub fn has(&self, name: &str) -> bool {
        self.fields.iter().any(|(n, _)| n == name)
    }

    /// Non-empty files submitted under any of the given field names.
    pub fn files(&self, fields: &[&str]) -> Vec<&UploadedFile> {
        self.files
            .iter()
            .filter(|f| fields.contains(&f.field.as_str()) && !f.data.is_empty())
            .collect()
    }
}

/// Decodes `%XX` escapes (and `+` as space when `plus_as_space`).
/// Invalid escapes are kept literally; invalid UTF-8 is replaced.
pub fn percent_decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' if plus_as_space => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi << 4 | lo);
                        i += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parses `a=1&b=2` pairs as used by query strings and URL-encoded forms.
pub fn parse_urlencoded(input: &str) -> Vec<(String, String)> {
    input
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name, true), percent_decode(value, true))
        })
        .collect()
}

/// Encodes a value for use inside a URL query string.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("a%20b+c", true), "a b c");
        assert_eq!(percent_decode("a+b", false), "a+b");
        assert_eq!(percent_decode("Pok%C3%A9mon", true), "Pokémon");
        assert_eq!(percent_decode("100%", true), "100%");
        assert_eq!(percent_decode("%zz%4", true), "%zz%4");
        assert_eq!(percent_decode("%FF", true), "\u{FFFD}");
    }

    #[test]
    fn parses_pairs() {
        assert_eq!(
            parse_urlencoded("q=mario+kart&&empty=&flag"),
            vec![
                ("q".into(), "mario kart".into()),
                ("empty".into(), String::new()),
                ("flag".into(), String::new())
            ]
        );
    }

    #[test]
    fn encode_round_trips() {
        let s = "Xbox Series X|S & PS5 / Pokémon";
        assert_eq!(percent_decode(&percent_encode(s), true), s);
    }
}
