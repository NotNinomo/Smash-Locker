//! Mods that change the same thing, and which of them the game really shows.
//!
//! With ARCropolis (what OpenSmash installs) the folder that sorts first wins, whatever the order in mods.json says:
//! seen in test matches with two skins on one costume, both ways round. Without it the last in mods.json wins.
use crate::{check::{Finding, Level}, game::Game, roster, scan::{Added, Part, Scan}, state::Issue};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Clash {
    /// The winner first.
    pub mods: Vec<String>,
    /// "costume": two skins on one costume. "files": anything else.
    pub kind: String,
    pub fighter: Option<String>,
    pub slots: Vec<u16>,
    pub what: String,
    pub files: Vec<String>,
    /// Every file of the loser is covered, so it does nothing.
    pub hidden: bool,
}

pub fn arcropolis(g: &Game) -> bool {
    g.root.join("skyline").join("plugins").join("libarcropolis.nro").is_file()
}

/// The mods with the one whose files win first.
pub fn by_strength(g: &Game, active: &[String]) -> Vec<String> {
    let mut v = active.to_vec();
    if arcropolis(g) { v.sort() } else { v.reverse() }
    v
}

fn same(a: &std::path::Path, b: &std::path::Path, size: u64) -> bool {
    use std::io::Read;
    let (Ok(mut a), Ok(mut b)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let mut remaining = size;
    let mut x = vec![0; 64 * 1024];
    let mut y = vec![0; x.len()];
    while remaining > 0 {
        let n = remaining.min(x.len() as u64) as usize;
        if a.read_exact(&mut x[..n]).is_err() || b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
        remaining -= n as u64;
    }
    matches!((a.read(&mut x[..1]), b.read(&mut y[..1])), (Ok(0), Ok(0)))
}

// Added fighters number portraits locally, but their models occupy slots on the base fighter.
fn coordinate<'a>(fighter: &'a str, slot: u16, part: Part, added: &[&'a Added]) -> (&'a str, u16) {
    if part == Part::Portrait {
        if let Some(a) = added.iter().find(|a| a.id == fighter) {
            if let Some(first) = a.slots.first() {
                if let Some(actual) = first.checked_add(slot).filter(|c| a.slots.contains(c)) {
                    return (&a.base, actual);
                }
            }
        }
    }
    (fighter, slot)
}

pub fn find(strength: &[String], scans: &HashMap<String, Arc<Scan>>) -> Vec<Clash> {
    let added: Vec<_> = strength.iter().filter_map(|n| scans.get(n)?.added.as_ref()).collect();
    let mut owner: HashMap<&str, (usize, &crate::scan::ModFile)> = HashMap::new();
    let mut pairs: BTreeMap<(usize, usize), Vec<&crate::scan::ModFile>> = BTreeMap::new();
    let mut lost: HashMap<usize, usize> = HashMap::new();
    for (i, n) in strength.iter().enumerate() {
        let Some(s) = scans.get(n) else { continue };
        for f in s.files.iter().filter(|f| !f.is_patch) {
            let k = f.path.as_str();
            match owner.get(&k) {
                Some((w, wf)) => {
                    if wf.size == f.size && same(&wf.full, &f.full, f.size) { continue; }
                    pairs.entry((*w, i)).or_default().push(f);
                    *lost.entry(i).or_default() += 1;
                }
                None => { owner.insert(k, (i, f)); }
            }
        }
    }
    let mut out: Vec<Clash> = pairs.into_iter().map(|((w, l), files)| {
        let whole = scans[&strength[l]].files.iter().filter(|f| !f.is_patch).count();
        let skin: Vec<_> = files.iter().filter(|f| f.part == Part::Model && f.slot.is_some()).collect();
        let mut who = BTreeSet::new();
        let mut slots = BTreeSet::new();
        for f in &files {
            match (f.fighter.as_deref(), &f.slot) {
                (Some(id), Some(slot)) => {
                    let (id, slot) = coordinate(id, slot.slot, f.part, &added);
                    who.insert(id);
                    slots.insert(slot);
                }
                (Some(id), None) => { who.insert(id); }
                (None, Some(slot)) => { slots.insert(slot.slot); }
                _ => {}
            }
        }
        let parts: BTreeSet<Part> = files.iter().map(|f| f.part).collect();
        let fighter = (who.len() == 1).then(|| who.iter().next().unwrap().to_string());
        // (a skin over an added fighter's costume is that fighter's business, not the one's it runs on)
        let own = added.iter().copied().find(|a| !slots.is_empty() && slots.iter().all(|c| fighter.as_deref().map_or(false, |f| a.has(f, *c))));
        let fighter = own.map(|a| a.id.clone()).or(fighter);
        let name = own.map(|a| a.name.clone()).or_else(|| fighter.as_deref().map(|f| roster::find(f).map_or(crate::scan::title(f), |x| x.name.to_string())));
        let slots: Vec<u16> = slots.into_iter().collect();
        let things = parts.iter().map(|p| p.label().to_lowercase()).collect::<Vec<_>>().join(", ");
        let what = match &name {
            Some(n) if !slots.is_empty() => format!("{n} {}: {things}", roster::slots_text(&slots)),
            Some(n) => format!("{n}: {things}"),
            None => crate::check::cap(&things),
        };
        Clash {
            mods: vec![strength[w].clone(), strength[l].clone()],
            kind: if skin.is_empty() { "files" } else { "costume" }.into(),
            fighter, slots, what,
            hidden: lost.get(&l).copied().unwrap_or(0) >= whole && scans[&strength[l]].plugins.is_empty(),
            files: files.iter().map(|f| f.rel.clone()).collect(),
        }
    }).collect();
    out.sort_by_key(|c| (c.kind != "costume", std::cmp::Reverse(c.files.len())));
    out
}

fn issue(id: &str, level: Level, title: String, detail: String, fix: Option<&str>, mods: Vec<String>) -> Issue {
    Issue { finding: Finding { id: id.into(), level, title, detail, files: vec![], fix: fix.map(String::from) }, mods }
}

fn build_id(d: &[u8]) -> Option<String> {
    d.get(0x40..0x60).map(hex::encode)
}

/// Troubles between mods, or in OpenSmash's own set-up, that no one mod's files show.
pub fn issues(g: &Game, active: &[String], scans: &HashMap<String, Arc<Scan>>, counts: &HashMap<String, i64>) -> Vec<Issue> {
    let mut out = vec![];
    // the same code twice: both copies hook the game
    let mut ids: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut lines = vec![];
    for n in active {
        let Some(s) = scans.get(n) else { continue };
        for p in &s.plugins {
            let Ok(d) = std::fs::read(s.folder.join(p)) else { continue };
            if let Some(b) = build_id(&d) { ids.entry(b).or_default().push(n.clone()); }
            if crate::scan::memfind(&d, b"smashline_test") { lines.push(n.clone()); }
        }
        // two loaders for one thing
        if s.plugins.iter().any(|p| p.to_lowercase().ends_with("libarcropolis.nro")) {
            out.push(issue("own-arcropolis", Level::Broken, "It brings its own copy of ARCropolis".into(), "OpenSmash has one already, and two of them stop the game from starting.".into(), Some("turn-off"), vec![n.clone()]));
        }
    }
    for (_, mods) in ids.into_iter().filter(|x| x.1.len() > 1) {
        out.push(issue("twin-code", Level::Broken, "Two mods run the same code".into(), "Both change the game in the same places, which crashes it or doubles the effect. Keep one of them on.".into(), Some("keep-one"), mods));
    }
    if lines.len() > 1 {
        out.push(issue("twin-name", Level::Warn, "Two movesets use the same internal name".into(), "Their code plugins were both left with the default name, and only one of them loads.".into(), Some("keep-one"), lines));
    }
    let added: Vec<String> = active.iter().filter(|n| scans.get(*n).map_or(false, |s| s.adds)).cloned().collect();
    if added.len() > 4 {
        out.push(issue("many-fighters", Level::Warn, format!("{} new fighters are on", added.len()), "OpenSmash has room for four on the select screen. The others don't show.".into(), None, added));
    }
    // extra costumes: a number with nothing on it, below one that is taken, is a costume that crashes
    let mut extra: BTreeMap<String, BTreeMap<u16, Vec<String>>> = BTreeMap::new();
    let own: Vec<&Added> = scans.values().filter_map(|s| s.added.as_ref()).collect();
    for n in active {
        let Some(s) = scans.get(n).filter(|s| s.plugins.is_empty()) else { continue };
        for f in s.fighters() {
            for c in f.skin_slots.iter().filter(|c| **c > 7 && !own.iter().any(|a| a.has(&f.id, **c))) { extra.entry(f.id.clone()).or_default().entry(*c).or_default().push(n.clone()); }
        }
    }
    for (who, slots) in &extra {
        let first = counts.get(who).copied().unwrap_or(8).max(8) as u16;
        let top = *slots.keys().last().unwrap();
        if top > 60 { continue; } // (numbers that far up are for a new fighter that isn't here)
        let gaps: Vec<u16> = (first..top).filter(|c| !slots.contains_key(c)).collect();
        if !gaps.is_empty() {
            let name = roster::find(who).map_or(who.as_str(), |f| f.name);
            out.push(issue("gap", Level::Broken, format!("{name} has an empty extra costume"), format!("Nothing is on {}, but a costume above it is taken, so the select screen offers one that crashes.", roster::slots_text(&gaps)), Some("close-gap"),
                slots.iter().filter(|(c, _)| **c > gaps[0]).flat_map(|(_, m)| m.clone()).collect()));
        }
    }
    // whole select-screen lists
    let dbs: Vec<String> = active.iter().filter(|n| scans.get(*n).map_or(false, |s| s.files.iter().any(|f| f.path == "ui/param/database/ui_chara_db.prc"))).cloned().collect();
    if !dbs.is_empty() && (dbs.len() > 1 || !extra.is_empty() || active.iter().any(|n| scans.get(n).map_or(false, |s| s.adds))) {
        out.push(issue("whole-db", Level::Warn, "It replaces the whole fighter list".into(), "It holds a full copy of the select screen's list instead of only its changes, so other mods' new fighters and extra costumes can go missing.".into(), None, dbs));
    }
    // ARCropolis' own settings, left half-written by a crash: every start fails until they are gone
    let conf = g.skyline().join("sd").join("ultimate").join("arcropolis").join("config");
    let mut hurt = vec![];
    for e in walkdir::WalkDir::new(&conf).max_depth(3).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let n = e.file_name().to_string_lossy().to_string();
        let d = std::fs::read(e.path()).unwrap_or_default();
        let bad = match n.as_str() {
            "presets" | "workspace_list" | "mod_cache" => serde_json::from_slice::<serde_json::Value>(&d).is_err(),
            "workspace" | "version" | "logging_level" => d.is_empty() || d.iter().all(|b| *b == 0),
            _ => !d.is_empty() && d.iter().all(|b| *b == 0),
        };
        if bad { hurt.push(n); }
    }
    if !hurt.is_empty() {
        out.push(issue("arc-config", Level::Broken, "The mod loader's settings are damaged".into(), "A crash left them half-written, and the game can't start with mods until they're made again. Resetting them loses nothing you set here.".into(), Some("reset-arcropolis"), vec![]));
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_portrait_and_model_share_one_coordinate() {
        let shadow = Added { id: "shadow".into(), base: "sonic".into(), name: "Shadow".into(), slots: (66..74).collect() };
        assert_eq!(coordinate("shadow", 1, Part::Portrait, &[&shadow]), ("sonic", 67));
        assert_eq!(coordinate("sonic", 1, Part::Portrait, &[&shadow]), ("sonic", 1));
        assert_eq!(coordinate("shadow", 8, Part::Portrait, &[&shadow]), ("shadow", 8));
    }
}
