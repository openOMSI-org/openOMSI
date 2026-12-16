//! Just enough HTTP/1.1 for the owner's computer to answer the three requests of `join`: a
//! request read off the bytes that came, and an answer written. The owner's tunnel hands
//! every request to a plain local socket; this is what reads it. Anything that is not one of
//! those requests is turned away early and without being understood.

use super::join::BODY_MAX;

/// The most bytes a request's head (the line and the headers) may have.
pub const HEAD_MAX: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum Parse {
    /// Not all of it has come: read more.
    More,
    /// Turn it away with this status.
    Bad(u16),
    Done {
        method: String,
        path: String,
        body: Vec<u8>,
    },
}

/// The request in `buf`, when all of it is there.
pub fn parse(buf: &[u8]) -> Parse {
    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if buf.len() > HEAD_MAX {
            Parse::Bad(431)
        } else {
            Parse::More
        };
    };
    if end > HEAD_MAX {
        return Parse::Bad(431);
    }
    let Ok(head) = std::str::from_utf8(&buf[..end]) else {
        return Parse::Bad(400);
    };
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (first.next(), first.next(), first.next(), first.next())
    else {
        return Parse::Bad(400);
    };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Parse::Bad(400);
    }
    let mut length = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Parse::Bad(400);
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => match value.trim().parse::<usize>() {
                Ok(n) => length = n,
                Err(_) => return Parse::Bad(400),
            },
            // (a body that comes in pieces is not one of the three requests)
            "transfer-encoding" => return Parse::Bad(501),
            _ => {}
        }
    }
    if length > BODY_MAX {
        return Parse::Bad(413);
    }
    let body = &buf[end + 4..];
    if body.len() < length {
        return Parse::More;
    }
    Parse::Done {
        method: method.to_string(),
        path: target.split('?').next().unwrap_or("/").to_string(),
        body: body[..length].to_vec(),
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        410 => "Gone",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        _ => "Error",
    }
}

/// The answer to write, a JSON text with its status.
pub fn response(status: u16, json: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{json}",
        reason(status),
        json.len()
    )
    .into_bytes()
}

/// The status of a request turned away before it reached the host, as an answer.
pub fn refusal(status: u16) -> Vec<u8> {
    response(status, r#"{"error":"bad"}"#)
}
