//! Which sound card the DJ software plays on. The choice is kept for the next start.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio::sync::watch;

const FIRST_CHOICE: &str = "DDJ-FLX4";

pub struct Card {
    pub chosen: watch::Sender<String>,
    file: PathBuf,
}

impl Card {
    /// A card named at the start counts only for this run.
    pub fn load(folder: &Path, named: Option<String>) -> Self {
        let file = folder.join("card");
        let kept = || std::fs::read_to_string(&file).ok().filter(|name| !name.is_empty());
        let name = named.or_else(kept).unwrap_or(FIRST_CHOICE.into());
        Self { chosen: watch::Sender::new(name), file }
    }

    pub fn choose(&self, name: &str, connected: &[String]) -> Result<(), String> {
        if !connected.iter().any(|card| card == name) { return Err("no such sound card".into()) }
        self.chosen.send_if_modified(|chosen| std::mem::replace(chosen, name.into()) != name);
        std::fs::write(&self.file, name).map_err(|error| format!("cannot keep the sound card for the next start: {error}"))
    }

    pub fn message(&self) -> Value {
        json!({ "type": "cards", "card": *self.chosen.borrow(), "connected": connected() })
    }
}

/// The names of the sound cards that can play.
#[cfg(target_os = "macos")]
pub fn connected() -> Vec<String> {
    crate::insert::cards()
}

#[cfg(not(target_os = "macos"))]
pub fn connected() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_connected_card_and_refuses_others() {
        let folder = std::env::temp_dir().join(format!("rmx-net-link-card-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let card = Card::load(&folder, None);
        assert_eq!(*card.chosen.borrow(), FIRST_CHOICE);
        assert!(card.choose("Gone", &["Other".into()]).is_err());
        assert_eq!(*card.chosen.borrow(), FIRST_CHOICE);
        card.choose("Other", &["Other".into()]).unwrap();
        let (kept, named) = (Card::load(&folder, None), Card::load(&folder, Some("Named".into())));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(*kept.chosen.borrow(), "Other");
        assert_eq!(*named.chosen.borrow(), "Named");
    }
}
