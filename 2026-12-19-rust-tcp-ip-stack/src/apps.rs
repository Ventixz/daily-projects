//! Small servers on top of the socket API, used by the `tcpipd` binary and the tests.

use crate::stack::{Error, SocketId, Stack};
use std::time::Instant;

struct EchoConn {
    id: SocketId,
    pending: Vec<u8>,
    eof: bool,
}

/// RFC 862 echo: sends back every byte, closes after the client does.
pub struct Echo {
    port: u16,
    conns: Vec<EchoConn>,
    pub served: u64,
}

impl Echo {
    pub fn new(stack: &mut Stack, port: u16) -> Echo {
        stack.listen(port).expect("port free");
        Echo {
            port,
            conns: Vec::new(),
            served: 0,
        }
    }

    pub fn poll(&mut self, stack: &mut Stack, now: Instant) {
        while let Some(id) = stack.accept(self.port) {
            self.served += 1;
            self.conns.push(EchoConn {
                id,
                pending: Vec::new(),
                eof: false,
            });
        }
        let mut buf = [0u8; 16384];
        self.conns.retain_mut(|c| {
            // Read only while our own backlog is small: if the client stops reading our
            // echoes, we stop reading its data and our window closes. Backpressure.
            while !c.eof && c.pending.len() < 64 * 1024 {
                match stack.recv(c.id, &mut buf, now) {
                    Ok(0) => c.eof = true,
                    Ok(n) => c.pending.extend_from_slice(&buf[..n]),
                    Err(Error::WouldBlock) => break,
                    Err(_) => {
                        stack.close(c.id, now);
                        return false;
                    }
                }
            }
            while !c.pending.is_empty() {
                match stack.send(c.id, &c.pending, now) {
                    Ok(n) => {
                        c.pending.drain(..n);
                    }
                    Err(Error::WouldBlock) => break,
                    Err(_) => {
                        stack.close(c.id, now);
                        return false;
                    }
                }
            }
            if c.eof && c.pending.is_empty() {
                stack.close(c.id, now);
                return false;
            }
            true
        });
    }
}

struct HttpConn {
    id: SocketId,
    request: Vec<u8>,
    response: Option<Vec<u8>>,
}

/// Answers any GET with a plain-text page of stack counters, then closes.
pub struct Http {
    port: u16,
    conns: Vec<HttpConn>,
}

impl Http {
    pub fn new(stack: &mut Stack, port: u16) -> Http {
        stack.listen(port).expect("port free");
        Http {
            port,
            conns: Vec::new(),
        }
    }

    pub fn poll(&mut self, stack: &mut Stack, now: Instant) {
        while let Some(id) = stack.accept(self.port) {
            self.conns.push(HttpConn {
                id,
                request: Vec::new(),
                response: None,
            });
        }
        let mut buf = [0u8; 4096];
        let stats = format!(
            "{:#?}\nopen sockets: {}\n",
            stack.stats,
            stack.socket_count()
        );
        self.conns.retain_mut(|c| {
            if c.response.is_none() {
                loop {
                    match stack.recv(c.id, &mut buf, now) {
                        Ok(0) => break,
                        Ok(n) => c.request.extend_from_slice(&buf[..n]),
                        Err(Error::WouldBlock) => break,
                        Err(_) => {
                            stack.close(c.id, now);
                            return false;
                        }
                    }
                }
                let complete = c.request.windows(4).any(|w| w == b"\r\n\r\n");
                if complete || c.request.len() > 8192 {
                    let (status, body) = if c.request.starts_with(b"GET ") && complete {
                        ("200 OK", format!("hello from a user-space TCP/IP stack\n\n{stats}"))
                    } else {
                        ("400 Bad Request", "bad request\n".to_string())
                    };
                    c.response = Some(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .into_bytes(),
                    );
                }
            }
            if let Some(r) = &mut c.response {
                while !r.is_empty() {
                    match stack.send(c.id, r, now) {
                        Ok(n) => {
                            r.drain(..n);
                        }
                        Err(_) => break,
                    }
                }
                if r.is_empty() {
                    stack.close(c.id, now);
                    return false;
                }
            }
            true
        });
    }
}
