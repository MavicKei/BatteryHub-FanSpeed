//! Fan speeds: Libre Hardware Monitor's web server, and `nvidia-smi` for a card it does not tell of.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const SERVER: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 8085);
const WAIT: Duration = Duration::from_millis(800);
/// No more than this is read of an answer.
const MOST: u64 = 4 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Fan {
    pub id: String,
    pub name: String,
    pub value: u32,
}

/// The fans Libre Hardware Monitor knows; none when it does not answer.
pub fn web() -> Vec<Fan> {
    fetch().and_then(|body| parse(&body)).map(|tree| {
        let mut fans = Vec::new();
        walk(&tree, &mut fans);
        fans
    }).unwrap_or_default()
}

fn fetch() -> Option<String> {
    let mut s = TcpStream::connect_timeout(&SERVER, WAIT).ok()?;
    s.set_read_timeout(Some(WAIT)).ok()?;
    s.set_write_timeout(Some(WAIT)).ok()?;
    s.write_all(b"GET /data.json HTTP/1.0\r\nHost: 127.0.0.1:8085\r\nConnection: close\r\n\r\n").ok()?;
    let mut all = Vec::new();
    // A server that keeps the line open ends in a time out: what came is then tried as it is.
    let _ = s.take(MOST).read_to_end(&mut all);
    let all = String::from_utf8_lossy(&all);
    let (head, body) = all.split_once("\r\n\r\n")?;
    head.lines().next()?.contains(" 200").then(|| body.to_owned())
}

/// As much of JSON as the sensor tree needs.
pub enum Json {
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
    Other,
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Map(m) => m.iter().find(|p| p.0 == key).map(|p| &p.1),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Json::Text(t)) => t,
            _ => "",
        }
    }
}

pub fn parse(text: &str) -> Option<Json> {
    value(&mut text.trim_start_matches('\u{feff}').chars().peekable(), 0)
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn blank(c: &mut Chars) {
    while c.next_if(|x| x.is_whitespace()).is_some() {}
}

fn value(c: &mut Chars, depth: u32) -> Option<Json> {
    if depth > 64 {
        return None;
    }
    blank(c);
    match *c.peek()? {
        '"' => string(c).map(Json::Text),
        open @ ('[' | '{') => {
            c.next();
            let close = if open == '[' { ']' } else { '}' };
            let (mut list, mut map) = (Vec::new(), Vec::new());
            loop {
                blank(c);
                if c.next_if_eq(&close).is_some() {
                    break;
                }
                if open == '[' {
                    list.push(value(c, depth + 1)?);
                } else {
                    let key = string(c)?;
                    blank(c);
                    c.next_if_eq(&':')?;
                    map.push((key, value(c, depth + 1)?));
                }
                blank(c);
                if c.next_if_eq(&',').is_none() {
                    c.next_if_eq(&close)?;
                    break;
                }
            }
            Some(if open == '[' { Json::List(list) } else { Json::Map(map) })
        }
        _ => {
            let mut any = false;
            while c.next_if(|x| !matches!(x, ',' | ']' | '}') && !x.is_whitespace()).is_some() {
                any = true;
            }
            any.then_some(Json::Other)
        }
    }
}

fn string(c: &mut Chars) -> Option<String> {
    c.next_if_eq(&'"')?;
    let mut out = String::new();
    loop {
        match c.next()? {
            '"' => return Some(out),
            '\\' => match c.next()? {
                'n' | 't' | 'r' | 'b' | 'f' => out.push(' '),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| c.next()).collect();
                    out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
}

/// "1 234 RPM", "812,4 RPM": whole turns a minute.
pub fn rpm(value: &str) -> Option<u32> {
    let v = value.trim();
    let number = v.strip_suffix("RPM")?.replace(',', ".");
    let number: String = number.chars().filter(|c| !c.is_whitespace()).collect();
    number.parse::<f64>().ok().filter(|n| (0.0..1e6).contains(n)).map(|n| n.round() as u32)
}

pub fn walk(node: &Json, fans: &mut Vec<Fan>) {
    if let Some(value) = rpm(node.text("Value")) {
        // The id goes into choices.txt and settings.ini: nothing that breaks a line of either.
        let clean = |t: &str| t.replace(|c: char| c.is_control() || c == '"' || c == '\\', " ");
        fans.push(Fan { id: clean(node.text("SensorId")), name: clean(node.text("Text")), value });
    }
    if let Some(Json::List(children)) = node.get("Children") {
        for child in children {
            walk(child, fans);
        }
    }
}

/// An NVIDIA card's fan in percent and the card's name.
pub fn nvidia() -> Option<(u32, String)> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    // Only the one Windows has, not whatever of that name lies on the PATH.
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\nvidia-smi.exe");
    let mut child = Command::new(exe)
        .args(["--query-gpu=fan.speed,name", "--format=csv,noheader,nounits"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
        .ok()?;
    let until = Instant::now() + Duration::from_secs(3);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = String::new();
    child.stdout.take()?.take(4096).read_to_string(&mut out).ok()?;
    let (value, name) = out.lines().next()?.split_once(',')?;
    Some((value.trim().parse().ok()?, name.trim().replace(['"', '\\'], " ")))
}
