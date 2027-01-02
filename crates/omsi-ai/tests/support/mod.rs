#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub line: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl Seen {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

/// An answer: status, more headers, body, and how many bytes of it are really sent.
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    pub cut: Option<usize>,
}

pub fn answer(status: u16, body: impl Into<Vec<u8>>) -> Answer {
    Answer {
        status,
        headers: Vec::new(),
        body: body.into(),
        cut: None,
    }
}

/// A web server for one test, on a free port of this computer.
pub struct Mock {
    pub address: String,
    pub seen: Arc<Mutex<Vec<Seen>>>,
}

pub fn mock(reply: impl Fn(&Seen) -> Answer + Send + Sync + 'static) -> Mock {
    serve(TcpListener::bind("127.0.0.1:0").unwrap(), reply)
}

pub fn serve(
    listener: TcpListener,
    reply: impl Fn(&Seen) -> Answer + Send + Sync + 'static,
) -> Mock {
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (log, reply) = (seen.clone(), Arc::new(reply));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (log, reply) = (log.clone(), reply.clone());
            std::thread::spawn(move || {
                let Some(request) = read(&stream) else { return };
                log.lock().unwrap().push(request.clone());
                send(stream, &reply(&request));
            });
        }
    });
    Mock { address, seen }
}

fn read(stream: &TcpStream) -> Option<Seen> {
    let mut from = BufReader::new(stream);
    let mut seen = Seen::default();
    from.read_line(&mut seen.line).ok().filter(|n| *n > 0)?;
    loop {
        let mut line = String::new();
        from.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(':') else {
            break;
        };
        seen.headers
            .insert(name.to_lowercase(), value.trim().to_string());
    }
    let length = seen
        .headers
        .get("content-length")
        .map_or(0, |l| l.parse().unwrap());
    let mut body = vec![0; length];
    from.read_exact(&mut body).ok()?;
    seen.body = String::from_utf8(body).ok()?;
    Some(seen)
}

fn send(mut stream: TcpStream, answer: &Answer) {
    let mut head = format!(
        "HTTP/1.1 {} X\r\ncontent-length: {}\r\nconnection: close\r\n",
        answer.status,
        answer.body.len()
    );
    for (name, value) in &answer.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let body = &answer.body[..answer.cut.unwrap_or(answer.body.len())];
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}
