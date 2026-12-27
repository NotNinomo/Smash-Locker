//! What Smash Locker keeps for itself (mods/.locker/state.json): the edits made to each mod, test results, presets,
//! settings, and the history that undo walks.
use crate::{check::Finding, edit::Edit, game::Game};
use anyhow::Result;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TestNote {
    /// "ok" | "crashed" | "froze" | "slow"
    pub result: String,
    pub detail: String,
    pub shots: Vec<String>,
    pub when: u64,
    pub seconds: f32,
    /// The scan stamp of the mod that was tested: another one means the result is old.
    pub stamp: u64,
    pub picks: Vec<crate::boot::Pick>,
    /// Costumes the test didn't get to.
    pub left: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModState {
    /// The folder in the vault with the author's own files, once the mod has been edited.
    pub original: Option<String>,
    pub edit: Edit,
    pub test: Option<TestNote>,
    pub added: u64,
    /// The number in front of its folder's name is ours (it decides who wins a clash).
    pub numbered: bool,
    /// Findings the player has said are fine.
    pub hushed: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub downloads: usize,
    pub auto_test: bool,
    pub quick_install: bool,
    pub hide_adult: bool,
    pub motion: bool,
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { downloads: 3, auto_test: true, quick_install: true, hide_adult: true, motion: true, check_updates: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub mods: Vec<String>,
    pub made: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Update {
    pub file_id: u64,
    pub file: String,
    pub size: u64,
    pub date: u64,
    pub description: String,
    /// The installed file is gone from the page, so which file replaces it is the player's call.
    pub ask: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub mods: BTreeMap<String, ModState>,
    pub settings: Settings,
    pub presets: Vec<Preset>,
    pub updates: BTreeMap<String, Update>,
    pub updates_checked: u64,
}

fn read<T: DeserializeOwned + Default>(p: &Path) -> T {
    let get = |p: &Path| std::fs::read(p).ok().and_then(|d| serde_json::from_slice(&d).ok());
    get(p).or_else(|| get(&p.with_extension("bak"))).unwrap_or_default()
}

fn write<T: Serialize>(p: &Path, v: &T) -> Result<()> {
    std::fs::create_dir_all(p.parent().unwrap())?;
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    if p.is_file() {
        let _ = std::fs::copy(p, p.with_extension("bak"));
    }
    std::fs::rename(&tmp, p)?;
    Ok(())
}

impl State {
    pub fn load(g: &Game) -> State {
        read(&g.locker().join("state.json"))
    }
    pub fn save(&self, g: &Game) -> Result<()> {
        write(&g.locker().join("state.json"), self)
    }
}

/// One thing the player did, both ways round.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Step {
    pub id: u64,
    pub label: String,
    pub when: u64,
    /// Folders moved, in order (paths from mods/).
    pub moves: Vec<(String, String)>,
    /// mods.json entries that changed: name -> (before, after); null: not there.
    pub entries: BTreeMap<String, (Value, Value)>,
    pub order: (Vec<String>, Vec<String>),
    pub states: BTreeMap<String, (Option<ModState>, Option<ModState>)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Journal {
    pub steps: Vec<Step>,
    /// How many of the steps are done (the ones after it were undone).
    pub at: usize,
    pub next: u64,
}

impl Journal {
    pub fn load(g: &Game) -> Journal {
        read(&g.locker().join("journal.json"))
    }
    pub fn save(&self, g: &Game) -> Result<()> {
        write(&g.locker().join("journal.json"), self)
    }
}

/// A finding with the mod it is about, for the health page.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    #[serde(flatten)]
    pub finding: Finding,
    pub mods: Vec<String>,
}
