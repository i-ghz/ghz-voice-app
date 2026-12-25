//! A small HTTP server on this Mac, for the tests that need one.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

pub struct Answer(Vec<u8>);

impl Answer {
    pub fn json(status: u16, body: &str) -> Self {
        Self::bytes(status, body.as_bytes(), body.len())
    }

    /// `announced`: the length in the header, which can be a lie.
    pub fn bytes(status: u16, body: &[u8], announced: usize) -> Self {
        let head = format!(
            "HTTP/1.1 {status} X\r\ncontent-length: {announced}\r\nconnection: close\r\n\r\n"
        );
        Self([head.as_bytes(), body].concat())
    }

    pub fn redirect(to: &str) -> Self {
        let head = format!(
            "HTTP/1.1 302 X\r\nlocation: {to}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        );
        Self(head.into_bytes())
    }
}

/// Gives its answers one after the other, and keeps what it was asked.
pub struct Server {
    pub url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start(answers: impl IntoIterator<Item = Answer>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = requests.clone();
        let answers: Vec<_> = answers.into_iter().collect();
        std::thread::spawn(move || {
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_request(&mut stream);
                kept.lock().unwrap().push(request);
                let _ = stream.write_all(&answer.0);
            }
        });
        Self { url, requests }
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut read = Vec::new();
    let mut block = [0; 4096];
    loop {
        let text = String::from_utf8_lossy(&read).into_owned();
        if let Some(head) = text.find("\r\n\r\n") {
            let length = text[..head]
                .to_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok())
                .unwrap_or(0);
            let split = read.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
            if read.len() >= split + length {
                return text;
            }
        }
        match stream.read(&mut block).unwrap_or(0) {
            0 => return text,
            n => read.extend_from_slice(&block[..n]),
        }
    }
}
