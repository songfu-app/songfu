//! A stand-in server on this computer for the tests: it answers every request with a handler's reply and keeps
//! what it was asked.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use qrs_feedforge::Client;

pub const KEY: &str = "ffp_test_key_not_real";

#[derive(Debug, Clone)]
pub struct Req {
    pub method: String,
    /// Path and query.
    pub target: String,
    pub headers: HashMap<String, String>,
}

impl Req {
    pub fn query(&self, key: &str) -> Option<String> {
        let q = self.target.split_once('?')?.1;
        q.split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
    }
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    pub kind: &'static str,
    /// Say the body is this long but send only what `body` holds, then hang up (a connection cut part way).
    pub claim_len: Option<usize>,
}

pub fn json(status: u16, body: impl Into<String>) -> Reply {
    Reply {
        status,
        headers: vec![],
        body: body.into().into_bytes(),
        kind: "application/json",
        claim_len: None,
    }
}

pub fn bytes(body: Vec<u8>) -> Reply {
    Reply {
        status: 200,
        headers: vec![],
        body,
        kind: "application/octet-stream",
        claim_len: None,
    }
}

pub fn redirect(to: impl Into<String>) -> Reply {
    Reply {
        status: 302,
        headers: vec![("Location", to.into())],
        body: vec![],
        kind: "text/plain",
        claim_len: None,
    }
}

pub struct Server {
    pub base: String,
    log: Arc<Mutex<Vec<Req>>>,
}

impl Server {
    pub fn seen(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }
    pub fn client(&self) -> Client {
        Client::with_base(&self.base, KEY).unwrap()
    }
}

/// A server answering every request with `handler` (given the request and how many came before it).
pub fn serve(handler: impl Fn(&Req, usize) -> Reply + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (method, target) = (
                parts.next().unwrap_or("").to_string(),
                parts.next().unwrap_or("").to_string(),
            );
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let req = Req {
                method,
                target,
                headers,
            };
            let n = seen.lock().unwrap().len();
            let r = handler(&req, n);
            seen.lock().unwrap().push(req);
            let mut head = format!(
                "HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                r.status,
                r.kind,
                r.claim_len.unwrap_or(r.body.len())
            );
            for (k, v) in &r.headers {
                head += &format!("{k}: {v}\r\n");
            }
            let _ = stream.write_all(format!("{head}\r\n").as_bytes());
            let _ = stream.write_all(&r.body);
        }
    });
    Server { base, log }
}
