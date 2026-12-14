//! 最小 MQTT 3.1.1 over WebSocket 客户端
//! 地址与凭据来自用户配置（config::NetCfg），源码与二进制不含真实值
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tungstenite::{connect, Message};

#[derive(Clone, Default)]
pub struct Cfg {
    pub url: String,
    pub user: String,
    pub pass: String,
    pub topic: String,
}

pub enum Event {
    Data { temp: Option<String>, hum: Option<String> },
    /// true = 已收到 SUBACK，false = 断开
    Status(bool),
}

fn encode_len(mut n: usize, out: &mut Vec<u8>) {
    loop {
        let mut b = (n % 128) as u8;
        n /= 128;
        if n > 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            break;
        }
    }
}

fn push_str(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(&(s.len() as u16).to_be_bytes());
    buf.extend_from_slice(s.as_bytes());
}

fn packet(header: u8, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 5);
    v.push(header);
    encode_len(body.len(), &mut v);
    v.extend_from_slice(body);
    v
}

fn connect_packet(cfg: &Cfg, client_id: &str) -> Vec<u8> {
    let mut b = Vec::new();
    push_str(&mut b, "MQTT");
    b.push(4); // protocol level 3.1.1
    // clean session + 有凭据才置位 username/password
    let mut flags = 0x02u8;
    if !cfg.user.is_empty() {
        flags |= 0x80;
        if !cfg.pass.is_empty() {
            flags |= 0x40;
        }
    }
    b.push(flags);
    b.extend_from_slice(&60u16.to_be_bytes()); // keepalive
    push_str(&mut b, client_id);
    if !cfg.user.is_empty() {
        push_str(&mut b, &cfg.user);
        if !cfg.pass.is_empty() {
            push_str(&mut b, &cfg.pass);
        }
    }
    packet(0x10, &b)
}

fn subscribe_packet(topic: &str) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&1u16.to_be_bytes());
    push_str(&mut b, topic);
    b.push(0); // QoS 0
    packet(0x82, &b)
}

fn ping_packet() -> Vec<u8> {
    vec![0xC0, 0x00]
}

/// 读 MQTT varint 剩余长度：返回 (长度, 占用字节数)
fn decode_len(buf: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut len = 0usize;
    let mut mult = 1usize;
    let mut i = start;
    loop {
        let b = *buf.get(i)?;
        i += 1;
        len += ((b & 0x7f) as usize) * mult;
        if b & 0x80 == 0 {
            return Some((len, i - start));
        }
        mult *= 128;
        if mult > 128 * 128 * 128 {
            return None;
        }
    }
}

/// 数值字段：数字与字符串都接受
fn num_field(v: &serde_json::Value, k: &str) -> Option<String> {
    let raw = v.get(k)?;
    let f = raw
        .as_f64()
        .or_else(|| raw.as_str().and_then(|s| s.trim().parse::<f64>().ok()))?;
    if !f.is_finite() {
        return None;
    }
    Some(if f.fract() == 0.0 {
        format!("{}", f as i64)
    } else {
        format!("{:.1}", f)
    })
}

fn parse_payload(text: &str, cb: &mut dyn FnMut(Event)) {
    let v: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return,
    };
    let temp = num_field(&v, "temperature");
    let hum = num_field(&v, "humidity");
    if temp.is_some() || hum.is_some() {
        cb(Event::Data { temp, hum });
    }
}

/// 一个 WS 帧里可能打包多条 MQTT 报文：逐条走完
fn handle_frame(buf: &[u8], cb: &mut dyn FnMut(Event)) {
    let debug = std::env::var("MQTT_DEBUG").is_ok();
    let mut pos = 0usize;
    while pos < buf.len() {
        let hdr = buf[pos];
        let (len, nlen) = match decode_len(buf, pos + 1) {
            Some(v) => v,
            None => return,
        };
        let body_start = pos + 1 + nlen;
        let body_end = body_start + len;
        if body_end > buf.len() {
            return;
        }
        let body = &buf[body_start..body_end];
        match hdr >> 4 {
            3 => {
                if body.len() >= 2 {
                    let tlen = u16::from_be_bytes([body[0], body[1]]) as usize;
                    let mut pay = 2 + tlen;
                    if (hdr >> 1) & 0x03 > 0 {
                        pay += 2;
                    }
                    if pay <= body.len() {
                        let text = String::from_utf8_lossy(&body[pay..]).to_string();
                        if debug {
                            eprintln!("[mqtt] publish {:?}", text);
                        }
                        parse_payload(&text, cb);
                    }
                }
            }
            9 => cb(Event::Status(true)), // SUBACK
            _ => {
                if debug {
                    eprintln!("[mqtt] packet type={} len={}", hdr >> 4, len);
                }
            }
        }
        pos = body_end;
    }
}

fn session(cfg: &Cfg, cb: &mut dyn FnMut(Event), stop: &dyn Fn() -> bool) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let debug = std::env::var("MQTT_DEBUG").is_ok();
    use tungstenite::client::IntoClientRequest;
    let mut req = cfg.url.as_str().into_client_request().map_err(|e| e.to_string())?;
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        tungstenite::http::HeaderValue::from_static("mqtt"),
    );
    let (mut socket, _resp) = connect(req).map_err(|e| e.to_string())?;

    let cid = format!("web_iot_life-{:04}", std::process::id() % 10000);
    socket
        .send(Message::Binary(connect_packet(cfg, &cid)))
        .map_err(|e| e.to_string())?;

    match socket.get_mut() {
        tungstenite::stream::MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
        }
        tungstenite::stream::MaybeTlsStream::Rustls(s) => {
            let _ = s.get_ref().set_read_timeout(Some(Duration::from_secs(15)));
        }
        _ => {}
    }

    // CONNACK
    loop {
        match socket.read() {
            Ok(Message::Binary(b)) => {
                if b.first().map(|x| x >> 4) == Some(2) {
                    break;
                }
            }
            Ok(Message::Ping(v)) => {
                let _ = socket.send(Message::Pong(v));
            }
            Ok(_) => {}
            Err(e) => return Err(format!("connack: {e}")),
        }
    }

    socket
        .send(Message::Binary(subscribe_packet(&cfg.topic)))
        .map_err(|e| e.to_string())?;

    let mut last_tx = t0;
    loop {
        if stop() {
            return Err("配置已变更，连接关闭".into());
        }
        // 心跳：20 秒没给 broker 发过东西就补一个 PINGREQ
        if last_tx.elapsed() >= Duration::from_secs(20) {
            if debug {
                eprintln!("[mqtt] keepalive PINGREQ @ {:?}", t0.elapsed());
            }
            socket
                .send(Message::Binary(ping_packet()))
                .map_err(|e| format!("ping: {e}"))?;
            last_tx = std::time::Instant::now();
        }
        match socket.read() {
            Ok(Message::Binary(b)) => handle_frame(&b, cb),
            Ok(Message::Text(t)) => handle_frame(t.as_bytes(), cb),
            Ok(Message::Ping(v)) => {
                let _ = socket.send(Message::Pong(v));
            }
            Ok(Message::Close(f)) => {
                return Err(format!(
                    "broker close {:?} after {:?}",
                    f.map(|x| (x.code, x.reason.to_string())),
                    t0.elapsed()
                ))
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// generation 变化即视为旧连接作废（设置页改配置后用来重启连接）
pub fn spawn<F: FnMut(Event) + Send + 'static>(
    cfg: Cfg,
    generation: Arc<AtomicU64>,
    my_gen: u64,
    mut cb: F,
) {
    if cfg.url.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let mut attempt: u64 = 0;
        loop {
            if generation.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let stop = || generation.load(Ordering::SeqCst) != my_gen;
            let r = session(&cfg, &mut cb, &stop);
            if let Err(e) = r {
                eprintln!("[mqtt] 断开: {e}");
            }
            if stop() {
                return;
            }
            cb(Event::Status(false));
            attempt += 1;
            let delay = if attempt > 10 { 60 } else { 5 * attempt };
            std::thread::sleep(Duration::from_secs(delay));
        }
    });
}
