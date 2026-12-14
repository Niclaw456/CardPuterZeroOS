//! Just enough HTTP/1.1 and WebSocket framing for the phone page: one
//! request per connection, bounded heads and bodies, nothing indexed past
//! what came.

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Bytes of the input this request took.
    pub consumed: usize,
}

impl Request {
    /// A header, by its name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.header("cookie")?
            .split(';')
            .filter_map(|c| c.split_once('='))
            .find(|(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim())
    }

    pub fn query(&self, name: &str) -> Option<String> {
        form_value(self.query.as_bytes(), name)
    }
}

pub enum Parsed {
    More,
    Bad,
    TooLarge,
    Done(Request),
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

pub fn parse(input: &[u8], max_head: usize, max_body: usize) -> Parsed {
    let Some(end) = find(input, b"\r\n\r\n") else {
        return if input.len() > max_head {
            Parsed::Bad
        } else {
            Parsed::More
        };
    };
    if end > max_head {
        return Parsed::Bad;
    }
    let head = String::from_utf8_lossy(&input[..end]);
    let mut lines = head.split("\r\n");
    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    let [method, target, _version] = first[..] else {
        return Parsed::Bad;
    };
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut req = Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        headers,
        body: Vec::new(),
        consumed: end + 4,
    };
    if req.method == "POST" {
        let n: usize = req
            .header("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if n > max_body {
            return Parsed::TooLarge;
        }
        let start = end + 4;
        if input.len() < start + n {
            return Parsed::More;
        }
        req.body = input[start..start + n].to_vec();
        req.consumed = start + n;
    }
    Parsed::Done(req)
}

/// A value from `a=1&b=2`, with `+` and `%XX` decoded.
pub fn form_value(form: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(form);
    for pair in text.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if decode(k) == name {
            return Some(decode(v));
        }
    }
    None
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hexval = |c: u8| (c as char).to_digit(16);
                match (hexval(b[i + 1]), hexval(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct Response {
    code: u16,
    ty: &'static str,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
    cache: bool,
}

const SECURITY: &[(&str, &str)] = &[
    ("X-Frame-Options", "DENY"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "same-origin"),
    (
        "Content-Security-Policy",
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; connect-src 'self' ws: wss:; frame-ancestors 'none'",
    ),
];

impl Response {
    pub fn new(code: u16, ty: &'static str, body: Vec<u8>) -> Response {
        Response {
            code,
            ty,
            body,
            headers: Vec::new(),
            cache: false,
        }
    }

    pub fn text(code: u16, s: &str) -> Response {
        Response::new(code, "text/plain; charset=utf-8", s.as_bytes().to_vec())
    }

    pub fn redirect(to: &str) -> Response {
        Response::new(303, "text/plain; charset=utf-8", Vec::new()).header("Location", to)
    }

    pub fn header(mut self, k: &str, v: &str) -> Response {
        // A value with a line break would start a header of its own.
        if !v.contains(['\r', '\n']) {
            self.headers.push((k.to_string(), v.to_string()));
        }
        self
    }

    pub fn cache(mut self, on: bool) -> Response {
        self.cache = on;
        self
    }

    pub fn bytes(&self) -> Vec<u8> {
        let reason = match self.code {
            200 => "OK",
            303 => "See Other",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            413 => "Too Large",
            _ => "OK",
        };
        let mut h = format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Connection: close\r\nCache-Control: {}\r\n",
            self.code,
            self.ty,
            self.body.len(),
            if self.cache {
                "max-age=86400"
            } else {
                "no-store"
            }
        );
        for (k, v) in SECURITY {
            h.push_str(&format!("{k}: {v}\r\n"));
        }
        for (k, v) in &self.headers {
            h.push_str(&format!("{k}: {v}\r\n"));
        }
        h.push_str("\r\n");
        let mut out = h.into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

pub enum Frame {
    More,
    Bad,
    Done {
        fin: bool,
        op: u8,
        payload: Vec<u8>,
        consumed: usize,
    },
}

/// One WebSocket frame from a client: masked, as the spec has clients
/// send, and no bigger than `max`.
pub fn ws_frame(b: &[u8], max: usize) -> Frame {
    if b.len() < 2 {
        return Frame::More;
    }
    let fin = b[0] & 0x80 != 0;
    let op = b[0] & 0x0f;
    if b[1] & 0x80 == 0 {
        return Frame::Bad;
    }
    let (n, at) = match b[1] & 0x7f {
        126 => {
            if b.len() < 4 {
                return Frame::More;
            }
            (u16::from_be_bytes([b[2], b[3]]) as u64, 4)
        }
        127 => {
            if b.len() < 10 {
                return Frame::More;
            }
            let mut x = [0u8; 8];
            x.copy_from_slice(&b[2..10]);
            (u64::from_be_bytes(x), 10)
        }
        n => (n as u64, 2),
    };
    if n > max as u64 {
        return Frame::Bad;
    }
    let n = n as usize;
    if b.len() < at + 4 + n {
        return Frame::More;
    }
    let mask = [b[at], b[at + 1], b[at + 2], b[at + 3]];
    let payload: Vec<u8> = b[at + 4..at + 4 + n]
        .iter()
        .enumerate()
        .map(|(i, x)| x ^ mask[i & 3])
        .collect();
    Frame::Done {
        fin,
        op,
        payload,
        consumed: at + 4 + n,
    }
}
