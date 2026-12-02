//! `multipart/form-data` parsing (RFC 7578), used for photo uploads.

/// A malformed multipart body.
#[derive(Debug, PartialEq, Eq)]
pub struct MultipartError(pub &'static str);

/// One part of a multipart body.
#[derive(Debug)]
pub struct Part {
    pub name: String,
    /// Present (possibly empty) when the part came from a file input.
    pub filename: Option<String>,
    pub data: Vec<u8>,
}

/// Upper bound on parts, so a crafted body cannot make us allocate endlessly.
const MAX_PARTS: usize = 256;

/// Extracts the `boundary` parameter from a `Content-Type` header value.
pub fn boundary(content_type: &str) -> Option<String> {
    header_params(content_type)
        .into_iter()
        .find(|(key, _)| key == "boundary")
        .map(|(_, value)| value)
        .filter(|b| (1..=70).contains(&b.len()))
}

/// Splits a multipart body into its parts.
pub fn parse(body: &[u8], boundary: &str) -> Result<Vec<Part>, MultipartError> {
    let first = format!("--{boundary}").into_bytes();
    let separator = format!("\r\n--{boundary}").into_bytes();

    let start = find(body, &first, 0).ok_or(MultipartError("missing opening boundary"))?;
    let mut pos = start + first.len();
    let mut parts = Vec::new();
    loop {
        let rest = &body[pos..];
        if rest.starts_with(b"--") {
            return Ok(parts);
        }
        // Skip optional transport padding before the line break.
        let padding = rest
            .iter()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        if !rest[padding..].starts_with(b"\r\n") {
            return Err(MultipartError("malformed boundary line"));
        }
        pos += padding + 2;
        let end = find(body, &separator, pos).ok_or(MultipartError("missing closing boundary"))?;
        if parts.len() == MAX_PARTS {
            return Err(MultipartError("too many form fields"));
        }
        parts.push(parse_part(&body[pos..end])?);
        pos = end + separator.len();
    }
}

fn parse_part(raw: &[u8]) -> Result<Part, MultipartError> {
    let (head, data) = if let Some(rest) = raw.strip_prefix(b"\r\n") {
        (&[][..], rest)
    } else {
        let split = find(raw, b"\r\n\r\n", 0).ok_or(MultipartError("part has no header end"))?;
        (&raw[..split], &raw[split + 4..])
    };
    let head =
        std::str::from_utf8(head).map_err(|_| MultipartError("part headers are not UTF-8"))?;

    let mut name = None;
    let mut filename = None;
    for line in head.split("\r\n") {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("content-disposition") {
            for (param, value) in header_params(value) {
                match param.as_str() {
                    "name" => name = Some(value),
                    // Old browsers sent full paths; keep only the last component.
                    "filename" => {
                        filename = Some(value.rsplit(['/', '\\']).next().unwrap_or("").to_owned());
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(Part {
        name: name.ok_or(MultipartError("part has no name"))?,
        filename,
        data: data.to_vec(),
    })
}

/// Parses `token; key=value; key="quoted value"` parameters, skipping the
/// leading token. Keys are lower-cased. Browsers percent-encode quotes inside
/// file names, so quoted values never contain `"`.
fn header_params(value: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some((_, mut rest)) = value.split_once(';') else {
        return out;
    };
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
        if rest.is_empty() {
            return out;
        }
        let key_end = rest.find(['=', ';']).unwrap_or(rest.len());
        let key = rest[..key_end].trim().to_ascii_lowercase();
        rest = &rest[key_end..];
        let mut val = String::new();
        if let Some(after_eq) = rest.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(quoted) = after_eq.strip_prefix('"') {
                let close = quoted.find('"').unwrap_or(quoted.len());
                val.push_str(&quoted[..close]);
                rest = quoted.get(close + 1..).unwrap_or("");
                rest = &rest[rest.find(';').unwrap_or(rest.len())..];
            } else {
                let end = after_eq.find(';').unwrap_or(after_eq.len());
                val.push_str(after_eq[..end].trim());
                rest = &after_eq[end..];
            }
        }
        out.push((key, val));
    }
}

/// Finds `needle` in `haystack` at or after `from`.
fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let (&first, _) = needle.split_first()?;
    let last_start = haystack.len().checked_sub(needle.len())?;
    let mut i = from;
    while i <= last_start {
        let offset = haystack[i..=last_start].iter().position(|&b| b == first)?;
        let j = i + offset;
        if &haystack[j..j + needle.len()] == needle {
            return Some(j);
        }
        i = j + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &[u8] = b"preamble\r\n--XyZ\r\n\
Content-Disposition: form-data; name=\"title\"\r\n\r\n\
Breath of the Wild\r\n--XyZ\r\n\
Content-Disposition: form-data; name=\"photos\"; filename=\"C:\\\\pics\\\\box; art.jpg\"\r\n\
Content-Type: image/jpeg\r\n\r\n\
\xFF\xD8\xFF\r\n--XyZ\r\n\
Content-Disposition: form-data; name=\"camera\"; filename=\"\"\r\n\
Content-Type: application/octet-stream\r\n\r\n\
\r\n--XyZ--\r\n";

    #[test]
    fn parses_fields_and_files() {
        let parts = parse(BODY, "XyZ").unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].name, "title");
        assert_eq!(parts[0].filename, None);
        assert_eq!(parts[0].data, b"Breath of the Wild");
        assert_eq!(parts[1].filename.as_deref(), Some("box; art.jpg"));
        assert_eq!(parts[1].data, b"\xFF\xD8\xFF");
        assert_eq!(parts[2].filename.as_deref(), Some(""));
        assert!(parts[2].data.is_empty());
    }

    #[test]
    fn rejects_truncated_body() {
        assert!(parse(&BODY[..60], "XyZ").is_err());
        assert!(parse(b"no boundary here", "XyZ").is_err());
    }

    #[test]
    fn extracts_boundary() {
        assert_eq!(
            boundary("multipart/form-data; boundary=----WebKitFormBoundaryAbc"),
            Some("----WebKitFormBoundaryAbc".into())
        );
        assert_eq!(
            boundary("multipart/form-data; BOUNDARY=\"a b\""),
            Some("a b".into())
        );
        assert_eq!(boundary("multipart/form-data"), None);
    }

    #[test]
    fn finds_needles() {
        assert_eq!(find(b"abcabc", b"ca", 0), Some(2));
        assert_eq!(find(b"abcabc", b"abc", 1), Some(3));
        assert_eq!(find(b"ab", b"abc", 0), None);
        assert_eq!(find(b"abc", b"", 0), None);
    }
}
