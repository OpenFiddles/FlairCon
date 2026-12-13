//! Networking helper: LAN lobby discovery (UDP broadcast) +
//! framed TCP messages for local multiplayer. No internet
//! matchmaking/server — LAN only, by design for now.
//!
//! Discovery beacon (UDP, JSON): `{ "game": "...", "host": "...",
//! "port": 7777, "players": 1, "max_players": 4 }`
//! TCP framing: 4-byte big-endian length + JSON payload.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};

pub const DISCOVERY_PORT: u16 = 47_777;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Lobby {
    pub game: String,
    pub host: String,
    pub port: u16,
    pub players: u32,
    pub max_players: u32,
}

/// Broadcast "my lobby exists" on the LAN.
pub fn announce_lobby(lobby: &Lobby) -> Result<(), String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    sock.set_broadcast(true).map_err(|e| e.to_string())?;
    let payload = serde_json::to_vec(lobby).map_err(|e| e.to_string())?;
    sock.send_to(&payload, ("255.255.255.255", DISCOVERY_PORT))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Listen for lobby beacons for `timeout_ms`, return unique lobbies.
pub fn discover_lobbies(timeout_ms: u64) -> Vec<Lobby> {
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else {
        return vec![];
    };
    let _ = sock.set_read_timeout(Some(std::time::Duration::from_millis(timeout_ms)));
    let mut found: Vec<Lobby> = vec![];
    let mut buf = [0u8; 2048];
    while let Ok((n, _)) = sock.recv_from(&mut buf) {
        if let Ok(lobby) = serde_json::from_slice::<Lobby>(&buf[..n]) {
            if !found.contains(&lobby) {
                found.push(lobby);
            }
        }
    }
    found
}

/// Length-prefixed JSON message channel over TCP.
pub struct Channel {
    stream: TcpStream,
}

impl Channel {
    pub fn connect(addr: &str) -> Result<Self, String> {
        let stream = TcpStream::connect(addr).map_err(|e| e.to_string())?;
        let _ = stream.set_nodelay(true);
        Ok(Self { stream })
    }
    pub fn send<T: Serialize>(&mut self, msg: &T) -> Result<(), String> {
        let payload = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
        self.stream
            .write_all(&(payload.len() as u32).to_be_bytes())
            .and_then(|_| self.stream.write_all(&payload))
            .map_err(|e| e.to_string())
    }
    pub fn recv<T: for<'de> Deserialize<'de>>(&mut self) -> Result<T, String> {
        let mut len_buf = [0u8; 4];
        self.stream.read_exact(&mut len_buf).map_err(|e| e.to_string())?;
        let len = u32::from_be_bytes(len_buf) as usize;
        if len > 1_048_576 {
            return Err("message too large".into());
        }
        let mut buf = vec![0u8; len];
        self.stream.read_exact(&mut buf).map_err(|e| e.to_string())?;
        serde_json::from_slice(&buf).map_err(|e| e.to_string())
    }
}

pub fn host_listener(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("0.0.0.0", port)).map_err(|e| e.to_string())
}

pub fn accept(listener: &TcpListener) -> Result<Channel, String> {
    let (stream, _) = listener.accept().map_err(|e| e.to_string())?;
    Ok(Channel { stream })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tcp_framing_loopback() {
        let listener = host_listener(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut ch = accept(&listener).unwrap();
            let msg: serde_json::Value = ch.recv().unwrap();
            ch.send(&serde_json::json!({"echo": msg["hello"]})).unwrap();
        });
        let mut client = Channel::connect(&format!("127.0.0.1:{port}")).unwrap();
        client.send(&serde_json::json!({"hello": "flaircon"})).unwrap();
        let reply: serde_json::Value = client.recv().unwrap();
        assert_eq!(reply["echo"], "flaircon");
        server.join().unwrap();
    }
    #[test]
    fn lobby_json_roundtrip() {
        let l = Lobby { game: "ember-tri".into(), host: "Aly".into(), port: 7777, players: 1, max_players: 4 };
        let text = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<Lobby>(&text).unwrap(), l);
    }
}
