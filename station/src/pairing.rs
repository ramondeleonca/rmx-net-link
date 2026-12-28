//! Pairing: which devices may control the Station. A paired device keeps the secret, so it needs
//! to pair only once.

use qrcode::{QrCode, render::svg};
use serde_json::{Value, json};
use std::{io::Write, net::UdpSocket, path::Path, time::Duration};
use tokio::sync::Mutex;

const WAIT_AFTER_WRONG: Duration = Duration::from_secs(1);

pub struct Pairing {
    secret: String,
    pin: String,
    port: u16,
    /// Held while a wrong answer waits, so guesses cannot run side by side.
    guessing: Mutex<()>,
}

impl Pairing {
    /// Reads the secret from the folder, or makes one there. The PIN is new at every start.
    pub fn load(folder: &Path, port: u16) -> std::io::Result<Self> {
        let file = folder.join("secret");
        let secret = match std::fs::read_to_string(&file) {
            Ok(secret) if secret.len() == 32 => secret,
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {
                let secret = random::<16>()?.iter().map(|b| format!("{b:02x}")).collect::<String>();
                std::fs::create_dir_all(folder)?;
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create(true).truncate(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                options.open(file)?.write_all(secret.as_bytes())?;
                secret
            }
        };
        let pin = format!("{:06}", u32::from_le_bytes(random()?) % 1_000_000);
        Ok(Self { secret, pin, port, guessing: Mutex::new(()) })
    }

    /// Checks a `pair` message. Returns the secret for the device to keep.
    pub async fn check(&self, message: &Value) -> Option<&str> {
        let pairs = message["type"] == "pair";
        // A paired device never waits for someone else's guesses.
        if pairs && message["secret"] == self.secret { return Some(&self.secret) }
        let _one_at_a_time = self.guessing.lock().await;
        if pairs && message["pin"] == self.pin { return Some(&self.secret) }
        tokio::time::sleep(WAIT_AFTER_WRONG).await;
        None
    }

    /// The address of the Panel on this network, with the secret after the `#`, which browsers
    /// never send to a server.
    fn address(&self) -> Option<String> {
        // Connecting a UDP socket sends nothing. It only asks which of our addresses would be used.
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        Some(format!("http://{}:{}/", socket.local_addr().ok()?.ip(), self.port))
    }

    /// Everything a new device needs. Only for the Station's own computer.
    pub fn message(&self) -> Value {
        let address = self.address();
        let code = address.as_ref().and_then(|a| QrCode::new(format!("{a}#{}", self.secret)).ok());
        let image = code.map(|c| c.render::<svg::Color>().min_dimensions(240, 240).build());
        json!({ "type": "pairing", "address": address, "pin": self.pin, "code": image })
    }
}

fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keeps_the_secret_and_refuses_wrong_answers() {
        let folder = std::env::temp_dir().join(format!("rmx-net-link-pairing-{}", std::process::id()));
        let first = Pairing::load(&folder, 1).unwrap();
        let second = Pairing::load(&folder, 1).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(first.secret, second.secret);
        assert_eq!(first.check(&json!({"type": "pair", "pin": first.pin})).await, Some(first.secret.as_str()));
        assert!(second.check(&json!({"type": "pair", "secret": first.secret})).await.is_some());
        for wrong in [json!({"type": "pair"}), json!({"type": "pair", "pin": "", "secret": null}), json!({"type": "ping", "pin": first.pin})] {
            assert_eq!(first.check(&wrong).await, None, "{wrong}");
        }
    }
}
