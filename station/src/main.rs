//! The Station, so far: passes the DJ software's sound through to the controller, follows the
//! Link Session and shares both over WebSocket.
//! The messages are described in docs/PROTOCOL.md.

#[cfg(target_os = "macos")]
mod insert;

use axum::{
    Router,
    extract::{State, WebSocketUpgrade, ws::{Message, WebSocket}},
    response::{Html, Response},
    routing::get,
};
use rusty_link::{AblLink, SessionState};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::watch};

const BEATS_PER_BAR: f64 = 4.0;
/// Smaller jumps are Link's own fine clock corrections, about half a millisecond at 120 BPM.
const BEAT_TOLERANCE: f64 = 0.001;

/// The beat at one moment. With the tempo it gives the beat at any other moment.
#[derive(Clone, Copy, Debug)]
struct Timeline {
    tempo: f64,
    beat: f64,
    time: i64,
    peers: u64,
}

impl Timeline {
    fn read(link: &AblLink, session: &mut SessionState) -> Self {
        link.capture_app_session_state(session);
        let time = link.clock_micros();
        Self { tempo: session.tempo(), beat: session.beat_at_time(time, BEATS_PER_BAR), time, peers: link.num_peers() }
    }

    fn beat_at(&self, time: i64) -> f64 {
        self.beat + (time - self.time) as f64 * self.tempo / 60e6
    }

    /// Whether someone who knows only `self` would now be wrong.
    fn is_outdated_by(&self, now: &Self) -> bool {
        self.tempo != now.tempo || self.peers != now.peers || (self.beat_at(now.time) - now.beat).abs() > BEAT_TOLERANCE
    }

    fn message(&self) -> Message {
        Message::text(json!({
            "type": "link", "tempo": self.tempo, "beat": self.beat, "time": self.time, "peers": self.peers,
        }).to_string())
    }
}

/// `Ok` while sound passes through, otherwise what the Insert is waiting for.
type InsertState = Result<(), String>;

fn insert_message(state: &InsertState) -> Message {
    Message::text(json!({ "type": "insert", "running": state.is_ok(), "waiting": state.as_ref().err() }).to_string())
}

#[derive(Clone)]
struct Station {
    link: Arc<AblLink>,
    timeline: watch::Receiver<Timeline>,
    insert: watch::Receiver<InsertState>,
}

impl Station {
    /// Joins the Link Session and never sets its tempo. If nobody is there yet, it starts one at
    /// 120 BPM, which programs that join later adopt.
    fn start(insert: watch::Receiver<InsertState>) -> Self {
        let link = Arc::new(AblLink::new(120.0));
        link.enable(true);
        let mut session = SessionState::new();
        let (sender, timeline) = watch::channel(Timeline::read(&link, &mut session));
        let reader = link.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            while !sender.is_closed() {
                tick.tick().await;
                let now = Timeline::read(&reader, &mut session);
                sender.send_if_modified(|sent| {
                    let outdated = sent.is_outdated_by(&now);
                    if outdated { *sent = now }
                    outdated
                });
            }
        });
        Self { link, timeline, insert }
    }

    fn answer(&self, text: &str) -> Message {
        let request: Value = serde_json::from_str(text).unwrap_or_default();
        Message::text(match request["type"].as_str() {
            Some("ping") => json!({ "type": "pong", "id": request["id"], "time": self.link.clock_micros() }),
            _ => json!({ "type": "error", "message": "unknown message" }),
        }.to_string())
    }

    async fn serve(mut self, mut socket: WebSocket) {
        self.timeline.mark_changed();
        self.insert.mark_changed();
        loop {
            let reply = tokio::select! {
                Ok(()) = self.timeline.changed() => self.timeline.borrow_and_update().message(),
                Ok(()) = self.insert.changed() => insert_message(&self.insert.borrow_and_update()),
                received = socket.recv() => match received {
                    Some(Ok(Message::Text(text))) => self.answer(&text),
                    Some(Ok(Message::Binary(_))) => self.answer(""),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                },
            };
            if socket.send(reply).await.is_err() { return }
        }
    }

    fn router(self) -> Router {
        Router::new()
            .route("/", get(|| async { Html(include_str!("index.html")) }))
            .route("/ws", get(|State(station): State<Station>, upgrade: WebSocketUpgrade| async move {
                let response: Response = upgrade.max_message_size(4096).on_upgrade(|socket| station.serve(socket));
                response
            }))
            .with_state(self)
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    // Only this computer can connect until Pairing exists, unless the DJ names another address.
    let mut args = std::env::args().skip(1);
    let address = args.next().unwrap_or("127.0.0.1:4730".into());
    let program = args.next().unwrap_or("rekordbox".into());
    let card = args.next().unwrap_or("DDJ-FLX4".into());
    let listener = TcpListener::bind(&address).await?;
    println!("open http://{}", listener.local_addr()?);
    let insert = start_insert(program, card);
    axum::serve(listener, Station::start(insert).router()).await
}

#[cfg(target_os = "macos")]
fn start_insert(program: String, card: String) -> watch::Receiver<InsertState> {
    let (sender, state) = watch::channel(Err("Starting.".into()));
    std::thread::spawn(move || {
        insert::keep_running(&program, &card, |now| {
            sender.send_if_modified(|last| {
                let changed = *last != now;
                if changed {
                    println!("sound: {}", now.as_ref().err().map_or("passing through", |waiting| waiting));
                    *last = now;
                }
                changed
            });
        })
    });
    state
}

/// The Windows Insert waits for a test of the virtual sound card. See docs/adr/0002.
#[cfg(not(target_os = "macos"))]
fn start_insert(_: String, _: String) -> watch::Receiver<InsertState> {
    watch::channel(Err("Passing sound through works only on macOS so far.".into())).1
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{connect_async, tungstenite};

    #[test]
    fn only_real_changes_are_sent() {
        let sent = Timeline { tempo: 120.0, beat: 8.0, time: 1_000_000, peers: 1 };
        let later = Timeline { beat: 10.0, time: 2_000_000, ..sent };
        assert!(!sent.is_outdated_by(&later));
        assert!(!sent.is_outdated_by(&Timeline { beat: 10.0005, ..later }));
        assert!(sent.is_outdated_by(&Timeline { beat: 10.01, ..later }));
        assert!(sent.is_outdated_by(&Timeline { tempo: 121.0, ..later }));
        assert!(sent.is_outdated_by(&Timeline { peers: 2, ..later }));
    }

    fn waiting() -> (watch::Sender<InsertState>, watch::Receiver<InsertState>) {
        watch::channel(Err("no card".into()))
    }

    async fn connect(insert: watch::Receiver<InsertState>) -> impl StreamExt<Item = tungstenite::Result<tungstenite::Message>> + SinkExt<tungstenite::Message> + Unpin {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, Station::start(insert).router()).await });
        connect_async(format!("ws://{address}/ws")).await.unwrap().0
    }

    async fn next(socket: &mut (impl StreamExt<Item = tungstenite::Result<tungstenite::Message>> + Unpin)) -> Value {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.unwrap().unwrap().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn greets_answers_pings_and_survives_nonsense() {
        let mut socket = connect(waiting().1).await;
        let greeting = [next(&mut socket).await, next(&mut socket).await];
        assert!(greeting.iter().any(|m| m["type"] == "link"));
        assert!(greeting.iter().any(|m| m["type"] == "insert" && m["running"] == false && m["waiting"] == "no card"));
        for (sent, expected) in [("not json", "error"), (r#"{"type":"ping","id":7}"#, "pong")] {
            let _ = socket.send(sent.into()).await;
            let answer = loop {
                let message = next(&mut socket).await;
                if message["type"] != "link" { break message }
            };
            assert_eq!(answer["type"], expected);
            if expected == "pong" { assert!(answer["id"] == 7 && answer["time"].is_i64()) }
        }
    }

    #[tokio::test]
    async fn tells_when_sound_starts_passing_through() {
        let (sender, state) = waiting();
        let mut socket = connect(state).await;
        while next(&mut socket).await["type"] != "insert" {}
        sender.send(Ok(())).unwrap();
        let message = loop {
            let message = next(&mut socket).await;
            if message["type"] == "insert" { break message }
        };
        assert!(message["running"] == true && message["waiting"].is_null());
    }

    /// Joins whatever Link Session is on the network, without changing it.
    #[tokio::test]
    #[ignore = "needs a network that lets Link through"]
    async fn agrees_with_another_link_program() {
        let other = AblLink::new(97.0);
        other.enable(true);
        let mut socket = connect(waiting().1).await;
        let mut session = SessionState::new();
        let mut last = Value::Null;
        let settled = tokio::time::Instant::now() + Duration::from_secs(5);
        while let Ok(Some(Ok(message))) = tokio::time::timeout_at(settled, socket.next()).await {
            let message: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            if message["type"] == "link" { last = message }
        }
        let now = Timeline::read(&other, &mut session);
        let received = Timeline {
            tempo: last["tempo"].as_f64().unwrap(), beat: last["beat"].as_f64().unwrap(),
            time: last["time"].as_i64().unwrap(), peers: last["peers"].as_u64().unwrap(),
        };
        // Programs share the position in the bar, not the count of beats.
        let apart = (received.beat_at(now.time) - now.beat).rem_euclid(BEATS_PER_BAR);
        let apart = apart.min(BEATS_PER_BAR - apart);
        println!("{received:?}, {:.3} ms apart", apart * 60e3 / now.tempo);
        assert!(received.peers >= 1);
        assert!((received.tempo - now.tempo).abs() < 0.001);
        assert!(apart < 0.01);
    }
}
