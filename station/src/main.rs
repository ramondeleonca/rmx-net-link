//! The Station: passes the DJ software's sound through to the controller with our sounds mixed
//! in, follows the Link Session, and lets Panels control it over WebSocket.
//! The messages are described in docs/PROTOCOL.md.

mod choice;
mod controls;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod engine;
#[cfg(target_os = "macos")]
mod insert;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod isolate;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod listen;
mod pairing;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod release;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod scene;
mod sounds;
mod window;

use axum::{
    Router,
    extract::{ConnectInfo, State, WebSocketUpgrade, ws::{Message, WebSocket}},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use choice::Choice;
use controls::{BEATS_PER_BAR, Controls};
use engine::Shared;
use pairing::Pairing;
use rusty_link::{AblLink, SessionState};
use serde_json::{Value, json};
use sounds::{BUTTONS, Sound};
use std::{hash::{DefaultHasher, Hash, Hasher}, net::SocketAddr, path::PathBuf, sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::Duration};
use tokio::{net::TcpListener, sync::watch, time::{Instant, sleep_until}};

const PAGE: &str = include_str!("../../panel/dist/index.html");
/// Smaller jumps are Link's own fine clock corrections, about half a millisecond at 120 BPM.
const BEAT_TOLERANCE: f64 = 0.001;
/// A bigger jump, in beats, means that Link's beat is another one now.
const LINK_JUMP: f64 = 0.05;
/// A device whose finger is on the X-PAD counts as lost after this long without a message.
const LOST_AFTER: Duration = Duration::from_secs(4);
const METER_EVERY: Duration = Duration::from_millis(60);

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
    controls: Arc<watch::Sender<Controls>>,
    shared: Arc<Shared>,
    pairing: Arc<Pairing>,
    program: Arc<Choice>,
    card: Arc<Choice>,
    /// The names on the buttons, for each Bank.
    names: Arc<Vec<Vec<String>>>,
    timeline: watch::Receiver<Timeline>,
    insert: watch::Receiver<InsertState>,
    /// The peaks of the Master, before and after our sounds.
    meters: watch::Receiver<[f32; 2]>,
}

impl Station {
    /// Joins the Link Session and never sets its tempo. If nobody is there yet, it starts one at
    /// 120 BPM, which programs that join later adopt.
    fn start(link: Arc<AblLink>, shared: Arc<Shared>, sounds: &[Sound], pairing: Pairing, [program, card]: [Arc<Choice>; 2], insert: watch::Receiver<InsertState>) -> Self {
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
        let (sender, meters) = watch::channel([0.0; 2]);
        let peaks = shared.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(METER_EVERY);
            while !sender.is_closed() {
                tick.tick().await;
                let now = [0, 1].map(|i| f32::from_bits(peaks.peaks[i].swap(0, Relaxed)));
                sender.send_if_modified(|sent| std::mem::replace(sent, now) != now);
            }
        });
        let names = sounds.chunks(BUTTONS).map(|bank| bank.iter().map(|s| s.name.clone()).collect()).collect();
        let station = Self {
            link, controls: Arc::new(watch::Sender::new(Controls::default())), shared,
            pairing: Arc::new(pairing), program, card, names: Arc::new(names), timeline, insert, meters,
        };
        let (hearing, mut linked) = (station.clone(), station.timeline.clone());
        tokio::spawn(async move {
            let mut last = *linked.borrow_and_update();
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            loop {
                tick.tick().await;
                if linked.has_changed().is_err() { break }
                let now = *linked.borrow_and_update();
                if (last.beat_at(now.time) - now.beat).abs() > LINK_JUMP { hearing.change(Controls::link_jumped) }
                last = now;
                let heard = hearing.shared.heard.lock().unwrap().take();
                if let Some(Some(heard)) = heard { hearing.change(|controls| controls.hear(heard)) }
            }
        });
        // A sound card that comes back starts without the Overdub loop and the music so far.
        let (looping, mut insert) = (station.clone(), station.insert.clone());
        tokio::spawn(async move {
            while insert.changed().await.is_ok() { looping.change(Controls::sound_restarted) }
        });
        station
    }

    /// Follows one message, and returns the answer if it needs one.
    fn answer(&self, message: &Value, panel: u64) -> Option<Value> {
        if message["type"] == "ping" {
            return Some(json!({ "type": "pong", "id": message["id"], "time": self.link.clock_micros() }));
        }
        if message["type"] == "bar" {
            let (now, link) = (self.link.clock_micros(), *self.timeline.borrow());
            self.change(|controls| controls.start_bar(now, link.beat_at(now), link.tempo));
            return None;
        }
        if let Some(answer) = self.program.answer(message).or_else(|| self.card.answer(message)) { return Some(answer) }
        let mut hit = Ok(None);
        self.change(|controls| hit = controls.follow(message, panel, self.link.clock_micros()));
        match hit {
            Ok(Some(sound)) => { self.shared.hits[sound].fetch_add(1, Relaxed); None }
            Ok(None) => None,
            Err(error) => Some(json!({ "type": "error", "message": error })),
        }
    }

    /// Changes the controls for the audio thread and for every Panel.
    fn change(&self, change: impl FnOnce(&mut Controls)) {
        self.controls.send_if_modified(|controls| {
            let before = controls.clone();
            change(controls);
            *self.shared.settings.lock().unwrap() = controls.settings();
            *controls != before
        });
    }

    fn controls_message(&self, controls: &Controls) -> Value {
        let mut message = json!(controls);
        message["type"] = json!("controls");
        message["names"] = json!(self.names[controls.bank]);
        message["loop"] = json!(controls.loop_names());
        message
    }

    /// Waits until the device has proved that it is paired. Returns whether it did.
    async fn pair(&self, socket: &mut WebSocket) -> bool {
        if socket.send(text(json!({ "type": "unpaired" }))).await.is_err() { return false }
        while let Some(Ok(message)) = socket.recv().await {
            let Message::Text(received) = message else { continue };
            let answer = match self.pairing.check(&parse(&received)).await {
                Some(secret) => json!({ "type": "paired", "secret": secret }),
                None => json!({ "type": "unpaired", "wrong": true }),
            };
            let paired = answer["type"] == "paired";
            if socket.send(text(answer)).await.is_err() { return false }
            if paired { return true }
        }
        false
    }

    async fn serve(mut self, mut socket: WebSocket, own_computer: bool) {
        if socket.send(text(json!({ "type": "page", "version": page_version() }))).await.is_err() { return }
        if own_computer {
            if socket.send(text(self.pairing.message())).await.is_err() { return }
        } else if !self.pair(&mut socket).await {
            return;
        }
        let mut controls = self.controls.subscribe();
        controls.mark_changed();
        let mut card = self.card.chosen.subscribe();
        card.mark_changed();
        let mut program = self.program.chosen.subscribe();
        program.mark_changed();
        self.timeline.mark_changed();
        self.insert.mark_changed();
        static PANELS: AtomicU64 = AtomicU64::new(0);
        let panel = PANELS.fetch_add(1, Relaxed);
        let mut touching = false;
        let mut heard = Instant::now();
        loop {
            let reply = tokio::select! {
                Ok(()) = self.timeline.changed() => self.timeline.borrow_and_update().message(),
                Ok(()) = self.insert.changed() => insert_message(&self.insert.borrow_and_update()),
                Ok(()) = self.meters.changed() => {
                    let [input, output] = *self.meters.borrow_and_update();
                    text(json!({ "type": "meters", "input": input, "output": output }))
                }
                Ok(()) = controls.changed() => text(self.controls_message(&controls.borrow_and_update())),
                Ok(()) = card.changed() => {
                    card.mark_unchanged();
                    text(self.card.message())
                }
                Ok(()) = program.changed() => {
                    program.mark_unchanged();
                    text(self.program.message())
                }
                () = sleep_until(heard + LOST_AFTER), if touching => break,
                received = socket.recv() => {
                    heard = Instant::now();
                    match received {
                        Some(Ok(Message::Text(received))) => {
                            let message = parse(&received);
                            let answer = self.answer(&message, panel);
                            touching = self.controls.borrow().is_held_by(panel);
                            match answer { Some(answer) => text(answer), None => continue }
                        }
                        Some(Ok(Message::Binary(_))) => text(json!({ "type": "error", "message": "unknown message" })),
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                        Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    }
                }
            };
            // A device that has gone can leave a send waiting for minutes.
            if !matches!(tokio::time::timeout(LOST_AFTER, socket.send(reply)).await, Ok(Ok(()))) { break }
        }
        if touching { self.change(|controls| controls.lose_panel(panel)) }
    }

    fn router(self) -> Router {
        Router::new()
            .route("/", get(|| async {
                // Other websites must not show the Panel inside theirs and trick the DJ into clicking it.
                ([(header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'")], Html(PAGE))
            }))
            .route("/icon.png", get(|| async { ([(header::CONTENT_TYPE, "image/png")], include_bytes!("../icons/touch.png")) }))
            .route("/ws", get(connect))
            .with_state(self)
    }
}

/// Changes with every change of the page, so that an open Panel can tell that it is outdated.
fn page_version() -> String {
    let mut hasher = DefaultHasher::new();
    PAGE.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

fn text(message: Value) -> Message {
    Message::text(message.to_string())
}

fn parse(received: &str) -> Value {
    serde_json::from_str(received).unwrap_or_default()
}

async fn connect(
    State(station): State<Station>, ConnectInfo(from): ConnectInfo<SocketAddr>, headers: HeaderMap, upgrade: WebSocketUpgrade,
) -> Response {
    let header = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let host = header(header::HOST).unwrap_or_default();
    // Browsers name the page that connects. Other websites must not control the Station.
    if header(header::ORIGIN).is_some_and(|origin| origin.split_once("://").map(|(_, page)| page) != Some(host)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // The name matters too: a website can point its own name at this computer.
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let own_computer = from.ip().is_loopback() && matches!(name, "127.0.0.1" | "localhost");
    upgrade.max_message_size(4096).on_upgrade(move |socket| station.serve(socket, own_computer))
}

fn main() -> std::io::Result<()> {
    let (options, args): (Vec<_>, Vec<_>) = std::env::args().skip(1).partition(|arg| arg.starts_with("--"));
    let runtime = tokio::runtime::Runtime::new()?;
    if options.iter().any(|option| option == "--no-window") {
        let (_, serving) = runtime.block_on(start(args))?;
        return runtime.block_on(serving);
    }
    match runtime.block_on(start(args)) {
        Ok((port, serving)) => {
            runtime.spawn(serving);
            window::run(port);
            Ok(())
        }
        // Opened from the Finder, nobody sees what is printed.
        Err(error) => { window::complain(&error.to_string()); Err(error) }
    }
}

/// Starts everything but the window. Returns the port and what then serves the Panels.
async fn start(args: Vec<String>) -> std::io::Result<(u16, impl Future<Output = std::io::Result<()>>)> {
    let mut args = args.into_iter();
    let address = args.next().unwrap_or("0.0.0.0:4730".into());
    let (program, card) = (args.next(), args.next());
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));

    let listener = TcpListener::bind(&address).await
        .map_err(|error| std::io::Error::new(error.kind(), format!("Cannot listen on {address}. Is the Station already running? ({error})")))?;
    let port = listener.local_addr()?.port();
    let kept = home.join(".config/rmx-net-link");
    let pairing = Pairing::load(&kept, port)?;
    let source = [Choice::program(&kept, program), Choice::card(&kept, card)].map(Arc::new);
    let sounds = Arc::new(sounds::load(&home.join("Music/rmx-net-link")));
    let link = Arc::new(AblLink::new(120.0));
    let shared = Arc::new(Shared::new(Controls::default().settings()));
    let insert = start_insert(source.clone(), shared.clone(), sounds.clone(), link.clone());
    println!("open http://127.0.0.1:{port} on this computer, then scan the code there with your phone");
    let router = Station::start(link, shared, &sounds, pairing, source, insert).router();
    Ok((port, axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).into_future()))
}

#[cfg(target_os = "macos")]
fn start_insert(source: [Arc<Choice>; 2], shared: Arc<Shared>, sounds: Arc<Vec<Sound>>, link: Arc<AblLink>) -> watch::Receiver<InsertState> {
    let (sender, state) = watch::channel(Err("Starting.".into()));
    let music = insert::Music { shared, sounds, link };
    std::thread::spawn(move || {
        insert::keep_running(|| source.each_ref().map(|choice| choice.chosen.borrow().clone()), &music, |now| {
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
fn start_insert(_: [Arc<Choice>; 2], _: Arc<Shared>, _: Arc<Vec<Sound>>, _: Arc<AblLink>) -> watch::Receiver<InsertState> {
    watch::channel(Err("Passing sound through works only on macOS so far.".into())).1
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{connect_async, tungstenite::{self, client::IntoClientRequest}};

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

    type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

    /// Starts a Station on a free port, and returns its address and PIN.
    async fn start(insert: watch::Receiver<InsertState>) -> (SocketAddr, String) {
        static FOLDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("rmx-net-link-main-{}-{}", std::process::id(), FOLDERS.fetch_add(1, Relaxed)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let pairing = Pairing::load(&folder.join("pairing"), address.port()).unwrap();
        let sounds = sounds::load(&folder);
        let source = [Choice::program(&folder, None), Choice::card(&folder, None)].map(Arc::new);
        std::fs::remove_dir_all(&folder).unwrap();
        let pin = pairing.message()["pin"].as_str().unwrap().to_owned();
        let shared = Arc::new(Shared::new(Controls::default().settings()));
        let station = Station::start(Arc::new(AblLink::new(120.0)), shared, &sounds, pairing, source, insert);
        let service = station.router().into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await });
        (address, pin)
    }

    async fn open(address: SocketAddr, host: &str, origin: Option<&str>) -> tungstenite::Result<Socket> {
        let mut request = format!("ws://{address}/ws").into_client_request().unwrap();
        request.headers_mut().insert("host", host.parse().unwrap());
        if let Some(origin) = origin { request.headers_mut().insert("origin", origin.parse().unwrap()); }
        connect_async(request).await.map(|(socket, _)| socket)
    }

    async fn connect(insert: watch::Receiver<InsertState>) -> Socket {
        let (address, _) = start(insert).await;
        open(address, &address.to_string(), None).await.unwrap()
    }

    async fn next_of(socket: &mut Socket, kind: &str) -> Value {
        loop {
            let message = next(socket).await;
            if message["type"] == kind { break message }
        }
    }

    async fn say(socket: &mut Socket, message: Value) {
        socket.send(message.to_string().into()).await.unwrap();
    }

    async fn next(socket: &mut Socket) -> Value {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.unwrap().unwrap().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn greets_answers_pings_and_survives_nonsense() {
        let mut socket = connect(waiting().1).await;
        assert_eq!(next_of(&mut socket, "insert").await["waiting"], "no card");
        socket.send("not json".into()).await.unwrap();
        next_of(&mut socket, "error").await;
        say(&mut socket, json!({"type": "ping", "id": 7})).await;
        let pong = next_of(&mut socket, "pong").await;
        assert!(pong["id"] == 7 && pong["time"].is_i64());
    }

    #[tokio::test]
    async fn other_devices_must_pair_and_other_websites_are_refused() {
        let (address, pin) = start(waiting().1).await;
        let own = address.to_string();
        assert!(open(address, &own, Some("http://evil.example")).await.is_err());
        assert!(open(address, &own, Some(&format!("http://{own}"))).await.is_ok());
        // Any other name for this computer has to pair, like another device.
        let mut phone = open(address, "192.168.1.5:4730", Some("http://192.168.1.5:4730")).await.unwrap();
        assert_eq!(next(&mut phone).await, json!({"type": "page", "version": page_version()}));
        assert_eq!(next(&mut phone).await, json!({"type": "unpaired"}));
        say(&mut phone, json!({"type": "set", "level": 0.1})).await;
        assert_eq!(next(&mut phone).await["wrong"], true);
        say(&mut phone, json!({"type": "pair", "pin": pin})).await;
        assert_eq!(next(&mut phone).await["type"], "paired");
        assert_eq!(next_of(&mut phone, "controls").await["level"], 0.5);
    }

    #[tokio::test]
    async fn panels_stay_in_sync_and_a_lost_one_is_reported() {
        let (address, _) = start(waiting().1).await;
        let host = address.to_string();
        let mut one = open(address, &host, None).await.unwrap();
        let mut two = open(address, &host, None).await.unwrap();
        next_of(&mut two, "controls").await;
        say(&mut one, json!({"type": "set", "hold": false})).await;
        assert_eq!(next_of(&mut two, "controls").await["hold"], false);
        say(&mut one, json!({"type": "pad", "zone": 3})).await;
        assert_eq!(next_of(&mut two, "controls").await["zone"], 3);
        drop(one);
        let after = next_of(&mut two, "controls").await;
        assert!(after["zone"] == 3 && after["lost"] == true, "{after}");
        say(&mut two, json!({"type": "stop"})).await;
        assert!(next_of(&mut two, "controls").await["zone"].is_null());
    }

    #[tokio::test]
    async fn tells_when_sound_starts_passing_through() {
        let (sender, state) = waiting();
        let mut socket = connect(state).await;
        next_of(&mut socket, "insert").await;
        sender.send(Ok(())).unwrap();
        let message = next_of(&mut socket, "insert").await;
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
