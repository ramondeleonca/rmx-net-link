//! What the Insert works on: the program whose sound it takes, and the sound card that program
//! plays on. Each choice is kept for the next start.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio::sync::watch;

pub struct Choice {
    pub chosen: watch::Sender<String>,
    /// Names the file that keeps the choice, and with an "s" the message about it.
    kind: &'static str,
    offered: fn() -> Vec<String>,
    file: PathBuf,
}

impl Choice {
    /// The sound card. One named at the start counts only for this run.
    pub fn card(folder: &Path, named: Option<String>) -> Self {
        Self::load(folder, "card", "DDJ-FLX4", cards, named)
    }

    /// The program. One named at the start counts only for this run.
    pub fn program(folder: &Path, named: Option<String>) -> Self {
        Self::load(folder, "program", "rekordbox", programs, named)
    }

    fn load(folder: &Path, kind: &'static str, first: &str, offered: fn() -> Vec<String>, named: Option<String>) -> Self {
        let file = folder.join(kind);
        let kept = || std::fs::read_to_string(&file).ok().filter(|name| !name.is_empty());
        let name = named.or_else(kept).unwrap_or(first.into());
        Self { chosen: watch::Sender::new(name), kind, offered, file }
    }

    /// Follows a message about this choice, and returns the answer.
    pub fn answer(&self, message: &Value) -> Option<Value> {
        if message["type"] != format!("{}s", self.kind) { return None }
        let chosen = message[self.kind].as_str().map_or(Ok(()), |name| self.choose(name));
        Some(chosen.map_or_else(|error| json!({ "type": "error", "message": error }), |()| self.message()))
    }

    fn choose(&self, name: &str) -> Result<(), String> {
        if !(self.offered)().iter().any(|offered| offered == name) { return Err(format!("no such {}", self.kind)) }
        self.chosen.send_if_modified(|chosen| std::mem::replace(chosen, name.into()) != name);
        std::fs::write(&self.file, name).map_err(|error| format!("cannot keep the {} for the next start: {error}", self.kind))
    }

    pub fn message(&self) -> Value {
        json!({ "type": format!("{}s", self.kind), self.kind: *self.chosen.borrow(), "connected": (self.offered)() })
    }
}

/// The names of the sound cards that can play.
#[cfg(target_os = "macos")]
use crate::insert::cards;
/// The names of the programs that use audio.
#[cfg(target_os = "macos")]
use crate::insert::programs;

#[cfg(not(target_os = "macos"))]
fn cards() -> Vec<String> {
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
fn programs() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_an_offered_choice_and_refuses_others() {
        let folder = std::env::temp_dir().join(format!("rmx-net-link-choice-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let load = |kind, named| Choice::load(&folder, kind, "First", || vec!["Other".into()], named);
        let card = load("card", None);
        assert_eq!(*card.chosen.borrow(), "First");
        assert!(card.answer(&json!({ "type": "programs", "program": "Other" })).is_none());
        assert_eq!(card.answer(&json!({ "type": "cards", "card": "Gone" })).unwrap()["type"], "error");
        assert_eq!(*card.chosen.borrow(), "First");
        assert_eq!(card.answer(&json!({ "type": "cards", "card": "Other" })).unwrap()["card"], "Other");
        let (kept, named, program) = (load("card", None), load("card", Some("Named".into())), load("program", None));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(*kept.chosen.borrow(), "Other");
        assert_eq!(*named.chosen.borrow(), "Named");
        assert_eq!(*program.chosen.borrow(), "First");
    }
}
