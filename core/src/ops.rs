//! The locker itself: everything the window can ask for.
use crate::{arcidx::ArcIndex, boot, check::{self, Finding, Level}, conflicts::{self, Clash}, edit::{self, Edit, Move, SlotMap}, game::{Game, GameInfo}, install::safe_name, scan::Added,
    manifest::Manifest, prcx, roster, scan::{self, FighterUse, PartUse, Scan}, slots, state::*};
use anyhow::{anyhow, bail, Context, Result};
use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type Emit = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// The folder this app writes for the select screen to offer extra costumes. Not one of the player's mods.
pub const EXTRAS: &str = "Extra costumes (Smash Locker)";
const HISTORY: usize = 40;
/// Changed whenever the checker's answers do.
const CHECKER: u32 = 3;

pub struct Seen {
    pub scan: Arc<Scan>,
    pub findings: Vec<Finding>,
    pub online: check::Online,
    with_arc: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Kept { stamp: u64, with_arc: bool, checker: u32, findings: Vec<Finding>, online: check::Online }

pub struct Locker {
    pub game: Game,
    pub helper: PathBuf,
    pub emit: Emit,
    pub state: Mutex<State>,
    journal: Mutex<Journal>,
    op: Mutex<()>,
    seen: Mutex<HashMap<String, Arc<Seen>>>,
    kept: Mutex<HashMap<String, Kept>>,
    arc: Mutex<Option<Arc<ArcIndex>>>,
    slot_map: Mutex<Option<Arc<SlotMap>>>,
    db: Mutex<Option<Arc<prcx::P>>>,
    /// The fighters the mods here add, as of the last look: whose mod, whether it's on.
    pub added: Mutex<Vec<(String, bool, Added)>>,
    pub vanilla: crate::vanilla::Vanilla,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModView {
    pub id: String,
    pub title: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub category: String,
    pub enabled: bool,
    pub summary: String,
    pub fighters: Vec<FighterUse>,
    /// The fighter it adds.
    pub adds: Option<Added>,
    pub parts: Vec<PartUse>,
    pub size: u64,
    pub files: usize,
    pub plugins: Vec<String>,
    pub findings: Vec<Finding>,
    pub verdict: String,
    pub online: check::Online,
    pub test: Option<TestNote>,
    pub test_stale: bool,
    pub previews: usize,
    pub image: Option<String>,
    pub gb: Option<u64>,
    pub file_id: Option<u64>,
    pub edit: Edit,
    pub edited: bool,
    pub added: u64,
    pub update: Option<Update>,
    /// Changes when its files do (pictures and models are asked for with it).
    pub stamp: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub game: GameInfo,
    pub mods: Vec<ModView>,
    pub clashes: Vec<Clash>,
    pub issues: Vec<Issue>,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub presets: Vec<Preset>,
    pub settings: Settings,
    pub indexed: bool,
    pub updates_checked: u64,
}

fn uniq(taken: impl Fn(&str) -> bool, base: &str) -> String {
    if !taken(base) { return base.to_string(); }
    (2..).map(|n| format!("{base} ({n})")).find(|n| !taken(n)).unwrap()
}

/// A mod's folder without the number that decides its strength.
fn unnumbered(n: &str) -> &str {
    let b = n.as_bytes();
    if b.len() > 3 && b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2] == b' ' { &n[3..] } else { n }
}

/// "Fighter_Sonic_c66-c73_ Ultimate Shadow" -> "Ultimate Shadow": the sorting prefixes authors put in front.
pub fn nice(leaf: &str) -> String {
    static RX: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(
        r"(?i)^[\[(]?(?:fighter|stage|sound|music|effects?|ui|param|misc|skin|item|victory)[\])]?[ _-]+(?:[\[(]?[a-z.&' ]+?[\])]?[ _-]+)?(?:(?:sfx|vfx|ui)[ _-]+)?(?:[\[(]?c\d{2,3}(?:\s*[-,_ ]\s*c?\d{2,3})*[\])]?[ _-]+)?[ _-]*").unwrap());
    let t = RX.replace(unnumbered(leaf), "").replace('_', " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() < 3 { leaf.replace('_', " ").trim().to_string() } else { t }
}

fn title_of(name: &str, e: &Value, s: &Scan) -> String {
    let t = e["title"].as_str().unwrap_or("").trim();
    if e["gamebanana"].is_null() && t.is_empty() {
        return if s.info.display_name.is_empty() { nice(name) } else { s.info.display_name.clone() };
    }
    if e["locker_title"].as_bool() == Some(true) { return t.to_string(); }
    // (a pack's mods all carry the page's title: the folder says which one it is)
    let base = unnumbered(name);
    let head = safe_name(t);
    match base.strip_prefix(&head).and_then(|r| r.strip_prefix(" - ")) {
        Some(leaf) if !leaf.is_empty() => if s.info.display_name.is_empty() { nice(leaf) } else { s.info.display_name.clone() },
        _ if !t.is_empty() => t.to_string(),
        _ => nice(name),
    }
}

impl Locker {
    pub fn open(game: Game, helper: PathBuf, emit: Emit) -> Result<Arc<Locker>> {
        for d in ["cache", "vault", "trash", "staging", "downloads"] {
            std::fs::create_dir_all(game.locker().join(d))?;
        }
        let state = State::load(&game);
        let journal = Journal::load(&game);
        let kept = std::fs::read(game.cache().join("checks.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let l = Arc::new(Locker { vanilla: crate::vanilla::Vanilla::new(&game, &helper), game, helper, emit, state: Mutex::new(state), journal: Mutex::new(journal), op: Mutex::new(()),
            seen: Default::default(), kept: Mutex::new(kept), arc: Default::default(), slot_map: Default::default(), db: Default::default(), added: Default::default() });
        // (what a closed window left behind; downloads stay, to go on from)
        for e in std::fs::read_dir(crate::install::staging(&l.game)).into_iter().flatten().flatten() {
            let _ = boot::remove_tree(&e.path());
        }
        Ok(l)
    }

    /// Reads the game's own lists. The first time takes some seconds; checks are sharper once it is done.
    pub fn index(&self) -> Result<()> {
        let a = Arc::new(ArcIndex::load_or_make(&self.game, &self.helper)?);
        *self.arc.lock() = Some(a);
        let f = self.game.cache().join("slots.json");
        if !f.is_file() {
            use std::io::Write;
            let mut cmd = std::process::Command::new(self.game.python()?);
            cmd.arg(&self.helper).arg(&self.game.root).arg("slots").arg(&f).current_dir(&self.game.root).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
            let mut c = crate::game::quiet(&mut cmd).spawn()?;
            let names: Vec<&str> = roster::ROSTER.iter().flat_map(|f| f.folders.iter().copied()).collect();
            c.stdin.take().unwrap().write_all(names.join("\n").as_bytes())?;
            let o = c.wait_with_output()?;
            if !o.status.success() { bail!("reading the game's costumes: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")); }
        }
        *self.slot_map.lock() = Some(Arc::new(SlotMap::load(&f)?));
        if let Some(p) = self.vanilla.get("ui/param/database/ui_chara_db.prc") {
            *self.db.lock() = Some(Arc::new(prcx::parse(&std::fs::read(p)?)?));
        }
        Ok(())
    }

    pub fn arc(&self) -> Option<Arc<ArcIndex>> {
        self.arc.lock().clone()
    }

    pub fn toast(&self, kind: &str, text: impl Into<String>) {
        (self.emit)("toast", json!({"kind": kind, "text": text.into()}));
    }
    pub fn changed(&self) {
        (self.emit)("changed", Value::Null);
    }

    pub fn folder(&self, name: &str) -> PathBuf {
        self.game.mods().join(name)
    }

    /// A mod's files and what the checks say of them, from memory when nothing in it changed.
    pub fn look(&self, name: &str) -> Result<Arc<Seen>> {
        let scan = Arc::new(scan::scan(&self.folder(name))?);
        let arc = self.arc();
        if let Some(s) = self.seen.lock().get(name) {
            if s.scan.stamp == scan.stamp && s.scan.folder == scan.folder && s.with_arc == arc.is_some() { return Ok(s.clone()); }
        }
        let old = self.kept.lock().get(name).filter(|k| k.stamp == scan.stamp && k.checker == CHECKER && (k.with_arc || arc.is_none())).cloned();
        let s = Arc::new(match old {
            Some(k) => Seen { findings: k.findings, online: k.online, with_arc: arc.is_some(), scan },
            None => Seen { findings: check::check(&scan, arc.as_deref()), online: check::online(&scan), with_arc: arc.is_some(), scan },
        });
        self.kept.lock().insert(name.into(), Kept { stamp: s.scan.stamp, with_arc: s.with_arc, checker: CHECKER, findings: s.findings.clone(), online: s.online.clone() });
        self.seen.lock().insert(name.into(), s.clone());
        Ok(s)
    }

    pub fn look_all(&self, names: &[String]) -> HashMap<String, Arc<Seen>> {
        names.par_iter().filter_map(|n| self.look(n).ok().map(|s| (n.clone(), s))).collect()
    }

    pub fn save_checks(&self) {
        if let Ok(d) = serde_json::to_vec(&*self.kept.lock()) {
            let f = self.game.cache().join("checks.json");
            let _ = std::fs::write(f.with_extension("tmp"), d).and_then(|_| std::fs::rename(f.with_extension("tmp"), f));
        }
    }

    fn counts(&self) -> HashMap<String, i64> {
        let Some(db) = self.db.lock().clone() else { return Default::default() };
        roster::ROSTER.iter().filter_map(|f| prcx::chara_row(&db, f.ui[0]).map(|(_, n)| (f.id.to_string(), n))).collect()
    }

    /// Remembers which mods add a fighter. The answer has the mods' titles.
    fn note_added(&self, m: &Manifest, names: &[String], seen: &HashMap<String, Arc<Seen>>) -> Vec<(String, bool, Added)> {
        let v: Vec<(String, bool, Added)> = names.iter().filter_map(|n| Some((n.clone(), m.enabled(n), seen.get(n)?.scan.added.clone()?))).collect();
        *self.added.lock() = v.clone();
        v.into_iter().map(|(n, on, a)| (m.entry(&n).zip(seen.get(&n)).map_or(n.clone(), |(e, s)| title_of(&n, e, &s.scan)), on, a)).collect()
    }

    /// The fighters mods add, looked up now.
    pub fn look_added(&self) -> Result<Vec<(String, bool, Added)>> {
        let m = Manifest::load(&self.game)?;
        let names: Vec<String> = m.order().into_iter().filter(|n| n != EXTRAS).collect();
        Ok(self.note_added(&m, &names, &self.look_all(&names)))
    }

    /// The mods these can't be played without: the ones that add the fighters their skins are for.
    pub fn under(&self, mods: &[String]) -> Vec<String> {
        if self.look_added().is_err() { return vec![]; }
        let mut added = self.added.lock().clone();
        added.sort_by_key(|a| !a.1);
        let mut out: Vec<String> = vec![];
        for s in mods.iter().filter_map(|n| self.look(n).ok()).filter(|s| s.scan.plugins.is_empty()) {
            for (f, c) in s.scan.fighters().iter().flat_map(|f| f.skin_slots.iter().map(|c| (f.id.as_str(), *c))) {
                let v: Vec<&String> = added.iter().filter(|a| a.2.has(f, c)).map(|a| &a.0).collect();
                if let Some(n) = v.first().filter(|_| !v.iter().any(|n| mods.contains(n) || out.contains(n))) { out.push(n.to_string()); }
            }
        }
        out
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let m = Manifest::load(&self.game)?;
        let names: Vec<String> = m.order().into_iter().filter(|n| n != EXTRAS).collect();
        let seen = self.look_all(&names);
        let scans: HashMap<String, Arc<Scan>> = seen.iter().map(|(k, v)| (k.clone(), v.scan.clone())).collect();
        let active: Vec<String> = m.active().into_iter().filter(|n| n != EXTRAS).collect();
        let strength = conflicts::by_strength(&self.game, &active);
        let added = self.note_added(&m, &names, &seen);
        let st = self.state.lock().clone();
        let mods = names.iter().filter_map(|n| {
            let (e, s) = (m.entry(n)?, seen.get(n)?);
            let ms = st.mods.get(n).cloned().unwrap_or_default();
            let findings: Vec<Finding> = check::over_added(s.findings.clone(), &s.scan, &added).into_iter().filter(|f| !ms.hushed.contains(&f.id)).collect();
            let stale = ms.test.as_ref().map_or(false, |t| t.stamp != s.scan.stamp);
            let num = |k: &str| e[k].as_u64().or_else(|| e[k].as_str().and_then(|t| t.parse().ok()));
            Some(ModView {
                id: n.clone(), title: title_of(n, e, &s.scan),
                author: e["author"].as_str().filter(|t| !t.is_empty()).unwrap_or(&s.scan.info.authors).to_string(),
                version: s.scan.info.version.clone(), description: s.scan.info.description.clone(),
                category: e["category"].as_str().unwrap_or("").to_string(), enabled: m.enabled(n), summary: s.scan.summary(),
                fighters: s.scan.fighters(), adds: s.scan.added.clone(), parts: s.scan.parts(), size: s.scan.size, files: s.scan.files.len(), plugins: s.scan.plugins.clone(),
                verdict: match &ms.test { Some(t) if !stale && t.result != "ok" => "broken", _ => check::verdict(&findings) }.into(),
                findings, online: s.online.clone(), test: ms.test.clone(), test_stale: stale, previews: s.scan.previews.len(),
                image: e["image"].as_str().filter(|t| t.starts_with("https://")).map(String::from), gb: num("gamebanana"), file_id: num("file_id"),
                edited: ms.original.is_some(), edit: ms.edit, added: ms.added, update: st.updates.get(n).cloned(), stamp: format!("{:x}", s.scan.stamp),
            })
        }).collect();
        let (undo, redo) = {
            let j = self.journal.lock();
            (j.at.checked_sub(1).and_then(|i| j.steps.get(i)).map(|s| s.label.clone()),
             j.steps.get(j.at).map(|s| s.label.clone()))
        };
        Ok(Snapshot {
            game: self.game.info(), mods, clashes: conflicts::find(&strength, &scans), issues: conflicts::issues(&self.game, &active, &scans, &self.counts()),
            undo, redo,
            presets: st.presets, settings: st.settings, indexed: self.arc.lock().is_some(), updates_checked: st.updates_checked,
        })
    }

    // ---- changes, each of them undoable

    fn mv(&self, from: &str, to: &str) -> Result<()> {
        let (a, b) = (self.game.mods().join(from), self.game.mods().join(to));
        if let Some(d) = b.parent() { std::fs::create_dir_all(d)?; }
        if b.exists() { bail!("{} is in the way", b.display()); }
        let mut wait = 0;
        loop {
            match std::fs::rename(&a, &b) {
                Ok(()) => return Ok(()),
                // (a virus scanner or Explorer still has a file of it open)
                Err(_) if wait < 12 && a.exists() => { wait += 1; std::thread::sleep(std::time::Duration::from_millis(120)); }
                Err(e) => return Err(e).with_context(|| format!("Windows wouldn't move \u{201c}{}\u{201d}. Something has it open", from.rsplit('/').next().unwrap_or(from))),
            }
        }
    }

    fn move_all(&self, moves: &[(String, String)]) -> Result<()> {
        if !moves.is_empty() && self.game.running() {
            bail!("The game is reading its mods. Close it first, then try again");
        }
        for (i, (a, b)) in moves.iter().enumerate() {
            if let Err(e) = self.mv(a, b) {
                for (a, b) in moves[..i].iter().rev() { let _ = self.mv(b, a); }
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn next_step(&self) -> u64 {
        let mut j = self.journal.lock();
        // An interrupted or failed save may have left an unjournaled recovery folder.
        j.next += 1;
        while self.game.locker().join("trash").join(j.next.to_string()).exists() { j.next += 1; }
        j.next
    }

    // Publish memory and discard old undo folders only after all three files are durable.
    // The caller holds the operation, journal and state locks in that order.
    fn persist(&self, moves: &[(String, String)], before: &Manifest, old: &State,
               m: &mut Manifest, state: &State, journal: &Journal) -> Result<()> {
        self.move_all(moves)?;
        let mut manifest_written = false;
        let mut state_written = false;
        let result = (|| -> Result<()> {
            self.extras(m)?;
            m.save(&self.game)?;
            manifest_written = true;
            state.save(&self.game)?;
            state_written = true;
            journal.save(&self.game)
        })();
        if let Err(error) = result {
            let mut failures = vec![];
            let mut restore = |r: Result<()>| {
                if let Err(e) = r { failures.push(e.to_string()); }
            };
            for (a, b) in moves.iter().rev() { restore(self.mv(b, a)); }
            restore(self.extras(&mut before.clone()));
            if manifest_written { restore(before.save(&self.game)); }
            if state_written { restore(old.save(&self.game)); }
            if !failures.is_empty() {
                bail!("Save failed ({error}). Recovery was incomplete. Keep the history folders: {}", failures.join(", "));
            }
            return Err(error.context("Couldn't save changes. Previous mods restored"));
        }
        Ok(())
    }

    /// Moves folders, then changes the lists, and notes how to take it back.
    pub fn commit(&self, id: u64, label: &str, moves: Vec<(String, String)>, change: impl FnOnce(&mut Manifest, &mut State) -> Result<()>) -> Result<()> {
        let _op = self.op.lock();
        let before = Manifest::load(&self.game)?;
        let mut journal = self.journal.lock();
        let mut live = self.state.lock();
        let sb = &*live;
        let (mut m, mut s) = (before.clone(), sb.clone());
        change(&mut m, &mut s)?;
        let mut step = Step { id, label: label.into(), when: now(), moves, order: (before.order(), m.order()), ..Default::default() };
        let names: BTreeSet<String> = before.order().into_iter().chain(m.order()).filter(|n| n != EXTRAS).collect();
        for n in &names {
            let (a, b) = (before.entry(n).cloned().unwrap_or(Value::Null), m.entry(n).cloned().unwrap_or(Value::Null));
            if a != b { step.entries.insert(n.clone(), (a, b)); }
        }
        for n in sb.mods.keys().chain(s.mods.keys()).collect::<BTreeSet<_>>() {
            let (a, b) = (sb.mods.get(n).cloned(), s.mods.get(n).cloned());
            if a != b { step.states.insert(n.clone(), (a, b)); }
        }
        let mut next = journal.clone();
        let mut retired = next.steps.split_off(next.at);
        next.steps.push(step);
        while next.steps.len() > HISTORY { retired.push(next.steps.remove(0)); }
        next.at = next.steps.len();
        self.persist(&next.steps[next.at - 1].moves, &before, sb, &mut m, &s, &next)?;
        *live = s;
        *journal = next;
        drop(live);
        drop(journal);
        for old in retired { self.forget(old.id); }
        self.changed();
        Ok(())
    }

    fn forget(&self, id: u64) {
        let _ = boot::remove_tree(&self.game.locker().join("trash").join(id.to_string()));
    }

    fn walk(&self, back: bool) -> Result<String> {
        let _op = self.op.lock();
        let mut j = self.journal.lock();
        let i = if back { j.at.checked_sub(1) } else { (j.at < j.steps.len()).then_some(j.at) }.ok_or(anyhow!("There's nothing to {}", if back { "undo" } else { "redo" }))?;
        let s = j.steps[i].clone();
        let mut m = Manifest::load(&self.game)?;
        let moves: Vec<(String, String)> = if back { s.moves.iter().rev().map(|(a, b)| (b.clone(), a.clone())).collect() } else { s.moves.clone() };
        let before = m.clone();
        for (n, (a, b)) in &s.entries {
            let v = if back { a } else { b };
            if v.is_null() { m.remove(n) } else { m.add(n, v.clone()) }
        }
        m.set_order(if back { s.order.0.clone() } else { s.order.1.clone() });
        let mut live = self.state.lock();
        let mut st = live.clone();
        for (n, (a, b)) in &s.states {
            match if back { a } else { b } { Some(v) => { st.mods.insert(n.clone(), v.clone()); } None => { st.mods.remove(n); } }
        }
        let mut next = j.clone();
        next.at = if back { i } else { i + 1 };
        self.persist(&moves, &before, &live, &mut m, &st, &next)?;
        *live = st;
        *j = next;
        drop(live);
        drop(j);
        self.changed();
        Ok(s.label)
    }

    pub fn undo(&self) -> Result<String> { self.walk(true) }
    pub fn redo(&self) -> Result<String> { self.walk(false) }

    /// What the mod holds as its author made it, for the editor.
    pub fn source(&self, name: &str) -> Result<Value> {
        let s = crate::scan::scan(&self.original(name))?;
        let edit = self.state.lock().mods.get(name).map(|m| m.edit.clone()).unwrap_or_default();
        Ok(json!({"fighters": s.fighters(), "parts": s.parts(), "edit": edit}))
    }

    pub fn history(&self) -> Value {
        let j = self.journal.lock();
        let steps: Vec<Value> = j.steps.iter().enumerate().map(|(i, s)| json!({"id": s.id, "label": s.label, "when": s.when, "done": i < j.at})).collect();
        json!({"steps": steps, "bytes": crate::vanilla::tree_size(&self.game.locker().join("trash"))})
    }

    /// Goes back (or forward) until step `id` is the last one done; 0: before them all.
    pub fn go_to(&self, id: u64) -> Result<()> {
        loop {
            let (at, want) = { let j = self.journal.lock(); (j.at, if id == 0 { 0 } else { j.steps.iter().position(|s| s.id == id).map(|i| i + 1).ok_or(anyhow!("that step is gone"))? }) };
            match at.cmp(&want) {
                std::cmp::Ordering::Equal => return Ok(()),
                std::cmp::Ordering::Greater => { self.undo()?; }
                std::cmp::Ordering::Less => { self.redo()?; }
            }
        }
    }

    /// Lets go of what history was keeping. It can't be taken back.
    pub fn clear_history(&self) -> Result<()> {
        let _op = self.op.lock();
        let mut j = self.journal.lock();
        let empty = Journal { next: j.next, ..Default::default() };
        empty.save(&self.game)?;
        let old = std::mem::replace(&mut *j, empty);
        drop(j);
        for s in old.steps { self.forget(s.id); }
        self.changed();
        Ok(())
    }

    /// The select screen's costume counts, for the extra costumes that are on.
    fn extras(&self, m: &mut Manifest) -> Result<()> {
        let mut used: BTreeMap<String, BTreeSet<u16>> = BTreeMap::new();
        let mut own: Vec<Added> = vec![];
        let names: Vec<_> = m.active().into_iter().filter(|n| n != EXTRAS).collect();
        let scans = self.look_all(&names);
        for n in &names {
            let s = scans.get(n).ok_or_else(|| anyhow!("Couldn't check costume slots for {n}"))?;
            own.extend(s.scan.added.clone());
            let own_db = s.scan.files.iter().any(|f| f.target == "ui/param/database/ui_chara_db.prc");
            if !s.scan.plugins.is_empty() || own_db { continue; }
            for f in s.scan.fighters() {
                used.entry(f.id).or_default().extend(f.skin_slots.iter().copied().filter(|c| (8..64).contains(c)));
            }
        }
        // (skins for an added fighter: its own mod says how many it has)
        for (f, v) in used.iter_mut() { v.retain(|c| !own.iter().any(|a| a.has(f, *c))); }
        used.retain(|_, v| !v.is_empty());
        let dir = self.folder(EXTRAS);
        if used.is_empty() {
            if dir.is_dir() && !self.game.running() { boot::remove_tree(&dir)?; }
            m.remove(EXTRAS);
            return Ok(());
        }
        let Some(db) = self.db.lock().clone() else { return Ok(()) };
        write_extras(&dir, &edit::costume_counts(&db, &used))?;
        m.add(EXTRAS, json!({"enabled": true, "title": EXTRAS, "author": "Smash Locker", "category": "Extra costume slots"}));
        Ok(())
    }

    pub fn toggle(&self, names: &[String], on: bool) -> Result<()> {
        let label = match names { [one] => format!("{} {}", if on { "Turned on" } else { "Turned off" }, self.label(one)), _ => format!("Turned {} {} mods", if on { "on" } else { "off" }, names.len()) };
        self.commit(self.next_step(), &label, vec![], |m, _| { for n in names { if m.entry(n).is_some() { m.set_enabled(n, on); } } Ok(()) })
    }

    pub fn label(&self, name: &str) -> String {
        let e = Manifest::load(&self.game).ok().and_then(|m| m.entry(name).cloned()).unwrap_or(Value::Null);
        match self.look(name) { Ok(s) => title_of(name, &e, &s.scan), Err(_) => nice(name) }
    }

    /// Exactly these on, every other off.
    pub fn only(&self, names: &[String], label: &str) -> Result<()> {
        self.commit(self.next_step(), label, vec![], |m, _| { for n in m.order() { let on = names.contains(&n) || n == EXTRAS; m.set_enabled(&n, on); } Ok(()) })
    }

    pub fn remove(&self, names: &[String]) -> Result<()> {
        let id = self.next_step();
        let st = self.state.lock().clone();
        let mut moves = vec![];
        for n in names {
            moves.push((n.clone(), format!(".locker/trash/{id}/{n}")));
            if let Some(o) = st.mods.get(n).and_then(|s| s.original.clone()) {
                moves.push((format!(".locker/vault/{o}"), format!(".locker/trash/{id}/.original {o}")));
            }
        }
        let label = match names { [one] => format!("Removed {}", self.label(one)), _ => format!("Removed {} mods", names.len()) };
        self.commit(id, &label, moves, |m, s| { for n in names { m.remove(n); s.mods.remove(n); s.updates.remove(n); } Ok(()) })
    }

    pub fn rename(&self, name: &str, title: &str) -> Result<()> {
        let t = title.trim().to_string();
        if t.is_empty() { bail!("Give it a name first"); }
        self.commit(self.next_step(), &format!("Renamed {} to {t}", self.label(name)), vec![], |m, _| {
            let e = m.entry_mut(name);
            e.insert("title".into(), json!(t));
            e.insert("locker_title".into(), json!(true));
            Ok(())
        })
    }

    pub fn hush(&self, name: &str, id: &str, on: bool) -> Result<()> {
        let mut s = self.state.lock();
        let h = &mut s.mods.entry(name.into()).or_default().hushed;
        h.retain(|x| x != id);
        if on { h.push(id.into()); }
        s.save(&self.game)?;
        drop(s);
        self.changed();
        Ok(())
    }

    /// The folder with the author's own files.
    pub fn original(&self, name: &str) -> PathBuf {
        match self.state.lock().mods.get(name).and_then(|s| s.original.clone()) {
            Some(o) => self.game.locker().join("vault").join(o),
            None => self.folder(name),
        }
    }

    pub fn render(&self, original: &Path, e: &Edit, dest: &Path) -> Result<edit::Report> {
        let (arc, map) = (self.arc(), self.slot_map.lock().clone());
        let vanilla = |v: &[String]| v.iter().filter_map(|p| self.vanilla.get(p).map(|f| (p.clone(), f))).collect::<HashMap<_, _>>();
        edit::render(&edit::Ctx { game: &self.game, arc: arc.as_deref(), slots: map.as_deref(), vanilla: &vanilla }, original, e, dest)
    }

    /// Puts a mod's costumes elsewhere and leaves parts out, from its untouched original.
    pub fn edit(&self, edits: &[(String, Edit)], label: Option<String>) -> Result<Vec<String>> {
        for (n, e) in edits.iter().filter(|x| !x.1.is_none()) {
            if e.moves.iter().any(|m| m.to != Some(m.from)) || !e.off.is_empty() { if let Ok(s) = self.look(n) { if !s.scan.plugins.is_empty() { bail!("{} can't be changed: {}", self.label(n), edit::LOCKED); } } }
        }
        let id = self.next_step();
        let st = self.state.lock().clone();
        let (mut moves, mut notes, mut after) = (vec![], vec![], vec![]);
        for (name, e) in edits {
            let mut e = e.clone();
            e.moves.retain(|m| m.to != Some(m.from));
            let had = st.mods.get(name).cloned().unwrap_or_default();
            if e.is_none() {
                let Some(o) = had.original.clone() else { continue };
                moves.push((name.clone(), format!(".locker/trash/{id}/{name}")));
                moves.push((format!(".locker/vault/{o}"), name.clone()));
                after.push((name.clone(), ModState { original: None, edit: Edit::default(), test: None, ..had }));
                continue;
            }
            let new = format!(".locker/trash/{id}/new {name}");
            let r = self.render(&self.original(name), &e, &self.game.mods().join(&new)).map_err(|x| { self.forget(id); x })?;
            notes.extend(r.notes);
            let o = match had.original.clone() {
                Some(o) => { moves.push((name.clone(), format!(".locker/trash/{id}/{name}"))); o }
                None => {
                    let o = uniq(|n| self.game.locker().join("vault").join(n).exists(), name);
                    moves.push((name.clone(), format!(".locker/vault/{o}")));
                    o
                }
            };
            moves.push((new, name.clone()));
            after.push((name.clone(), ModState { original: Some(o), edit: e, test: None, ..had }));
        }
        if after.is_empty() { return Ok(notes); }
        let label = label.unwrap_or_else(|| match edits { [(n, e)] if e.is_none() => format!("Put {} back as its author made it", self.label(n)), [(n, _)] => format!("Changed {}", self.label(n)), _ => format!("Changed {} mods", edits.len()) });
        self.commit(id, &label, moves, |_, s| { for (n, x) in after { s.mods.insert(n, x); } Ok(()) })?;
        Ok(notes)
    }

    /// Where a mod's costume (its number now) came from in the original.
    pub fn from_slot(&self, name: &str, fighter: &str, now: u16) -> u16 {
        self.state.lock().mods.get(name).and_then(|s| s.edit.moves.iter().find(|m| m.fighter == fighter && m.to == Some(now)).map(|m| m.from)).unwrap_or(now)
    }

    /// Moves one costume. The mod it lands on, if `swap`, takes the place this one leaves.
    pub fn place(&self, name: &str, fighter: &str, now: u16, to: u16, swap: Option<(String, u16)>) -> Result<Vec<String>> {
        let st = self.state.lock().clone();
        let with = |n: &str, from: u16, to: u16| {
            let mut e = st.mods.get(n).map(|s| s.edit.clone()).unwrap_or_default();
            e.moves.retain(|m| !(m.fighter == fighter && m.from == from));
            e.moves.push(Move { fighter: fighter.into(), from, to: Some(to) });
            e
        };
        let mut all = vec![(name.to_string(), with(name, self.from_slot(name, fighter, now), to))];
        let who = roster::find(fighter).map_or(fighter, |f| f.name);
        let mut label = format!("Moved {} to {who} c{to:02}", self.label(name));
        if let Some((other, at)) = swap {
            if other == name {
                let from = self.from_slot(name, fighter, at);
                all[0].1.moves.retain(|m| !(m.fighter == fighter && m.from == from));
                all[0].1.moves.push(Move { fighter: fighter.into(), from, to: Some(now) });
            } else {
                label = format!("Swapped {} and {}", self.label(name), self.label(&other));
                all.push((other.clone(), with(&other, self.from_slot(&other, fighter, at), now)));
            }
        }
        self.edit(&all, Some(label))
    }

    /// Makes `winner`'s files the ones the game shows where it and `loser` clash.
    pub fn win(&self, winner: &str, loser: &str) -> Result<()> {
        let id = self.next_step();
        let m = Manifest::load(&self.game)?;
        let active: Vec<String> = m.active().into_iter().filter(|n| n != EXTRAS).collect();
        let scans: HashMap<String, Arc<Scan>> = self.look_all(&active).into_iter().map(|(k, v)| (k, v.scan.clone())).collect();
        let strength = conflicts::by_strength(&self.game, &active);
        // everything that clashes with these two, and with those, keeps its order among itself
        let clashes = conflicts::find(&strength, &scans);
        let mut group = BTreeSet::from([winner.to_string(), loser.to_string()]);
        loop {
            let n = group.len();
            for c in &clashes { if c.mods.iter().any(|x| group.contains(x)) { group.extend(c.mods.iter().cloned()); } }
            if group.len() == n { break; }
        }
        let mut list: Vec<String> = strength.into_iter().filter(|n| group.contains(n) && n != winner).collect();
        let at = list.iter().position(|n| n == loser).ok_or(anyhow!("both mods have to be on"))?;
        list.insert(at, winner.to_string());
        let mut renames: Vec<(String, String)> = vec![];
        if conflicts::arcropolis(&self.game) {
            let taken = |n: &str| self.folder(n).exists();
            for (i, n) in list.iter().enumerate() {
                let to = format!("{:02} {}", (i + 1).min(99), if self.state.lock().mods.get(n).map_or(false, |s| s.numbered) { unnumbered(n) } else { n });
                if &to != n { renames.push((n.clone(), if taken(&to) && !list.contains(&to) { uniq(taken, &to) } else { to })); }
            }
        }
        // (by way of the bin, as one's new name can be another's old one)
        let mut moves: Vec<(String, String)> = renames.iter().map(|(a, _)| (a.clone(), format!(".locker/trash/{id}/{a}"))).collect();
        moves.extend(renames.iter().map(|(a, b)| (format!(".locker/trash/{id}/{a}"), b.clone())));
        let to = |n: &str| renames.iter().find(|r| r.0 == n).map_or(n.to_string(), |r| r.1.clone());
        self.commit(id, &format!("{} wins over {}", self.label(winner), self.label(loser)), moves, |m, s| {
            let list: Vec<String> = list.iter().map(|n| to(n)).collect();
            let mut order: Vec<String> = m.order().iter().map(|n| to(n)).collect();
            rename_all(m, s, &renames);
            // (the last one wins in OpenSmash's own list: the same winner there)
            let mut back = list.iter().rev();
            for n in order.iter_mut().filter(|n| list.contains(n)) { *n = back.next().unwrap().clone(); }
            m.set_order(order);
            Ok(())
        })
    }

    pub fn set_settings(&self, v: Settings) -> Result<()> {
        let mut s = self.state.lock();
        s.settings = v;
        s.save(&self.game)?;
        drop(s);
        self.changed();
        Ok(())
    }

    /// What each costume of a fighter holds, on and off.
    pub fn board(&self, fighter: &str) -> Result<Value> {
        let m = Manifest::load(&self.game)?;
        let names: Vec<String> = m.order().into_iter().filter(|n| n != EXTRAS).collect();
        let seen = self.look_all(&names);
        let strength = conflicts::by_strength(&self.game, &names);
        // an added fighter has a board of its own, and its costumes aren't on the one's it runs on
        let mut added: Vec<(bool, &Added)> = names.iter().filter_map(|n| Some((!m.enabled(n), seen.get(n)?.scan.added.as_ref()?))).collect();
        added.sort_by_key(|x| x.0);
        let own = added.iter().map(|x| x.1).find(|a| a.id == fighter);
        let (id, name, base) = match (own, roster::find(fighter)) {
            (Some(a), _) => (a.id.as_str(), a.name.as_str(), a.base.as_str()),
            (None, Some(f)) => (f.id, f.name, f.id),
            _ => bail!("no such fighter"),
        };
        let theirs = |c: u16| added.iter().any(|a| a.1.has(base, c));
        let mut slots: BTreeMap<u16, Vec<Value>> = own.map_or((0..8).collect(), |a| a.slots.clone()).into_iter().map(|i| (i, vec![])).collect();
        let mut whole = vec![];
        for n in &strength {
            let Some(s) = seen.get(n) else { continue };
            let on = m.enabled(n);
            for u in s.scan.fighters().into_iter().filter(|u| u.id == base || u.id == id) {
                // (portraits and the like that go by its own name count from 0)
                let number = |c: u16| match own { Some(a) if u.id != base => a.slots.get(c as usize).copied(), Some(a) => Some(c).filter(|c| a.slots.contains(c)), None => Some(c).filter(|c| !theirs(*c)) };
                for (c, at) in u.slots.iter().filter_map(|c| Some((*c, number(*c)?))) {
                    let v = slots.entry(at).or_default();
                    if v.iter().any(|x| x["mod"] == n.as_str()) { continue; }
                    let parts: BTreeSet<String> = s.scan.files.iter().filter(|x| x.fighter.as_deref() == Some(&u.id) && x.slot.as_ref().map(|r| r.slot) == Some(c)).map(|x| x.part.id()).collect();
                    v.push(json!({"mod": n, "on": on, "skin": u.skin_slots.contains(&c), "parts": parts}));
                }
                if u.any_slot && u.id == id { whole.push(json!({"mod": n, "on": on})); }
            }
        }
        let next = own.is_none().then(|| (8..).find(|c| !theirs(*c) && slots.get(c).map_or(true, |v| v.is_empty())).unwrap());
        Ok(json!({"id": id, "name": name, "base": base, "slots": slots.into_iter().map(|(k, v)| json!({"slot": k, "mods": v})).collect::<Vec<_>>(), "whole": whole, "next": next}))
    }

    /// The free costume to offer for one that is taken: one that is built alike first, then a new one.
    /// (the default costume goes last: it's the one most players keep as it is)
    pub fn free_slot(&self, fighter: &str, from: u16, taken: &BTreeSet<u16>) -> u16 {
        (0..8).filter(|c| !taken.contains(c)).min_by_key(|c| (slots::unlike(fighter, from, *c).is_some(), *c == 0, *c)).filter(|c| slots::unlike(fighter, from, *c).is_none())
            .unwrap_or_else(|| (8..).find(|c| !taken.contains(c)).unwrap())
    }

    /// The skins that are on, by fighter and costume.
    pub fn taken(&self) -> Result<HashMap<(String, u16), String>> {
        self.occupied(&mut HashMap::new())
    }

    pub(crate) fn occupied(&self, labels: &mut HashMap<String, String>) -> Result<HashMap<(String, u16), String>> {
        let m = Manifest::load(&self.game)?;
        let on: Vec<String> = m.active().into_iter().filter(|n| n != EXTRAS).collect();
        let seen = self.look_all(&on);
        for (name, seen) in &seen {
            if let Some(entry) = m.entry(name) {
                labels.insert(name.clone(), title_of(name, entry, &seen.scan));
            }
        }
        let mut out = HashMap::new();
        for n in conflicts::by_strength(&self.game, &on) {
            for u in seen.get(&n).into_iter().flat_map(|s| s.scan.fighters()) {
                for c in u.skin_slots { out.entry((u.id.clone(), c)).or_insert(n.clone()); }
            }
        }
        Ok(out)
    }

    /// The one-click answers to what the checks find.
    pub fn fix(&self, fix: &str, mods: &[String], arg: Option<&str>) -> Result<String> {
        match fix {
            "turn-off" => { self.toggle(mods, false)?; Ok("Turned off".into()) }
            "keep-one" => {
                let keep = arg.ok_or(anyhow!("which one?"))?;
                let off: Vec<String> = mods.iter().filter(|n| *n != keep).cloned().collect();
                self.toggle(&off, false)?;
                Ok("Done".into())
            }
            "reset-arcropolis" => {
                if self.game.running() { bail!("Close the game first"); }
                let d = self.game.skyline().join("sd").join("ultimate").join("arcropolis");
                let to = d.join(format!("config.damaged-{}", now()));
                std::fs::rename(d.join("config"), &to)?;
                self.changed();
                Ok("Reset. The game makes them again when it starts".into())
            }
            "close-gap" => {
                let counts = self.counts();
                let taken = self.taken()?;
                let mut by: BTreeMap<String, Vec<(u16, String)>> = BTreeMap::new();
                for ((f, c), n) in taken.into_iter().filter(|x| (8..60).contains(&x.0 .1) && self.look(&x.1).map_or(false, |s| s.scan.plugins.is_empty())) { by.entry(f).or_default().push((c, n)); }
                let mut edits: BTreeMap<String, Edit> = BTreeMap::new();
                for (f, mut v) in by {
                    v.sort();
                    let first = counts.get(&f).copied().unwrap_or(8).max(8) as u16;
                    for (i, (c, n)) in v.into_iter().enumerate() {
                        let to = first + i as u16;
                        if to == c { continue; }
                        let from = self.from_slot(&n, &f, c);
                        let e = edits.entry(n.clone()).or_insert_with(|| self.state.lock().mods.get(&n).map(|s| s.edit.clone()).unwrap_or_default());
                        e.moves.retain(|m| !(m.fighter == f && m.from == from));
                        e.moves.push(Move { fighter: f.clone(), from, to: Some(to) });
                    }
                }
                self.edit(&edits.into_iter().collect::<Vec<_>>(), Some("Closed the gap in the extra costumes".into()))?;
                Ok("The extra costumes are in a row again".into())
            }
            "unnest" | "match-portraits" | "fix-info" | "fix-config" => {
                let n = mods.first().ok_or(anyhow!("which mod?"))?;
                self.repair(n, fix)?;
                Ok("Fixed".into())
            }
            _ => bail!("there's no automatic fix for that"),
        }
    }

    /// Repairs that write new files: made on a copy that takes the mod's place, so undo has the old one.
    fn repair(&self, name: &str, fix: &str) -> Result<()> {
        let id = self.next_step();
        let src = self.folder(name);
        let new = format!(".locker/trash/{id}/new {name}");
        let dest = self.game.mods().join(&new);
        match fix {
            "unnest" => {
                let inner = scan::find_roots(&src).into_iter().find(|r| r != &src).ok_or(anyhow!("there's no mod inside it"))?;
                link_tree(&inner, &dest, &|_| None)?;
            }
            "match-portraits" => {
                let s = self.look(name)?;
                let u = s.scan.fighters().into_iter().find(|u| !u.skin_slots.is_empty()).ok_or(anyhow!("it has no skin"))?;
                let pics: BTreeSet<u16> = s.scan.files.iter().filter(|f| f.part == scan::Part::Portrait && f.fighter.as_deref() == Some(&u.id)).filter_map(|f| f.slot.as_ref().map(|r| r.slot)).collect();
                let map: HashMap<u16, u16> = pics.iter().copied().zip(u.skin_slots.iter().copied()).collect();
                link_tree(&src, &dest, &|rel| {
                    let (_, r) = slots::owner(rel)?;
                    let r = r?;
                    (rel.to_lowercase().starts_with("ui/") && r.fighter == u.id).then(|| map.get(&r.slot).map(|to| slots::with_slot(rel, &r, *to))).flatten()
                })?;
            }
            "fix-info" => {
                link_tree(&src, &dest, &|_| None)?;
                let i = &self.look(name)?.scan.info;
                let mut t = toml::Table::new();
                for (k, v) in [("display_name", if i.display_name.is_empty() { self.label(name) } else { i.display_name.clone() }), ("authors", i.authors.clone()), ("version", i.version.clone()), ("description", i.description.clone())] {
                    if !v.is_empty() { t.insert(k.into(), toml::Value::String(v)); }
                }
                std::fs::remove_file(dest.join("info.toml"))?;
                std::fs::write(dest.join("info.toml"), toml::to_string(&t)?)?;
            }
            _ => {
                link_tree(&src, &dest, &|_| None)?;
                let s = self.look(name)?;
                let Some(Ok(c)) = &s.scan.config else { bail!("its config.json can't be read") };
                let gone: std::collections::HashSet<String> = s.findings.iter().filter(|f| f.id == "promised").flat_map(|f| f.files.iter().map(|p| p.to_lowercase())).collect();
                let mut c = c.clone();
                for (_, v) in c["new-dir-files"].as_object_mut().into_iter().flatten() {
                    if let Some(a) = v.as_array_mut() { a.retain(|x| x.as_str().map_or(true, |x| !gone.contains(&x.to_lowercase()))); }
                }
                std::fs::remove_file(dest.join("config.json"))?;
                std::fs::write(dest.join("config.json"), serde_json::to_vec_pretty(&c)?)?;
            }
        }
        self.commit(id, &format!("Fixed {}", self.label(name)), vec![(name.into(), format!(".locker/trash/{id}/{name}")), (new, name.into())], |_, s| {
            if let Some(x) = s.mods.get_mut(name) { x.test = None; }
            Ok(())
        })
    }

    // ---- presets

    pub fn preset_save(&self, name: &str, id: Option<&str>) -> Result<()> {
        let m = Manifest::load(&self.game)?;
        let mods: Vec<String> = m.active().into_iter().filter(|n| n != EXTRAS).collect();
        let mut s = self.state.lock();
        match id.and_then(|i| s.presets.iter().position(|p| p.id == i)) {
            Some(i) => { s.presets[i].mods = mods; if !name.is_empty() { s.presets[i].name = name.into(); } }
            None => {
                let made = now();
                let id = uniq(|id| s.presets.iter().any(|p| p.id == id), &format!("{made:x}"));
                s.presets.push(Preset { id, name: name.into(), mods, made })
            }
        }
        s.save(&self.game)?;
        drop(s);
        self.changed();
        Ok(())
    }

    pub fn preset_drop(&self, id: &str) -> Result<()> {
        let mut s = self.state.lock();
        s.presets.retain(|p| p.id != id);
        s.save(&self.game)?;
        drop(s);
        self.changed();
        Ok(())
    }

    pub fn preset_use(&self, id: &str) -> Result<usize> {
        let p = self.state.lock().presets.iter().find(|p| p.id == id).cloned().ok_or(anyhow!("that preset is gone"))?;
        let have = Manifest::load(&self.game)?.order();
        self.only(&p.mods, &format!("Switched to {}", p.name))?;
        Ok(p.mods.iter().filter(|n| !have.contains(n)).count())
    }

    /// OpenSmash's own modpack form, so its launcher and Discord's share codes read it too.
    pub fn pack(&self, name: &str, mods: &[String]) -> Result<Value> {
        let m = Manifest::load(&self.game)?;
        let st = self.state.lock().clone();
        let list: Vec<Value> = mods.iter().filter_map(|n| {
            let e = m.entry(n)?;
            let mut o = json!({"name": n, "title": self.label(n), "enabled": true});
            for (k, to) in [("gamebanana", "gamebanana"), ("file_id", "file_id"), ("file", "file_name"), ("md5", "md5"), ("author", "author"), ("category", "category"), ("image", "image")] {
                if !e[k].is_null() && e[k] != "" { o[to] = e[k].clone(); }
            }
            if let Some(s) = st.mods.get(n).filter(|s| !s.edit.is_none()) { o["locker_edit"] = json!(s.edit); }
            Some(o)
        }).collect();
        Ok(json!({"format": "windowsmash-modpack", "version": 1, "name": name, "author": "", "description": "", "mods": list}))
    }

    pub fn share_code(&self, name: &str, mods: &[String]) -> Result<(String, usize)> {
        use base64::Engine;
        use std::io::Write;
        let p = self.pack(name, mods)?;
        let local = p["mods"].as_array().map_or(0, |a| a.iter().filter(|m| m["gamebanana"].is_null()).count());
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
        z.write_all(&serde_json::to_vec(&p)?)?;
        Ok((format!("WSPACK1:{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(z.finish()?)), local))
    }

    // ---- playing

    /// What would go wrong if the game started now.
    pub fn preflight(&self) -> Result<Vec<Issue>> {
        let s = self.snapshot()?;
        let mut out: Vec<Issue> = s.issues.into_iter().filter(|i| i.finding.level == Level::Broken).collect();
        for m in s.mods.iter().filter(|m| m.enabled) {
            if let Some(t) = m.test.as_ref().filter(|t| !m.test_stale && t.result != "ok") {
                out.push(Issue { finding: Finding { id: "test".into(), level: Level::Broken, title: "It failed its test launch".into(), detail: t.detail.clone(), files: vec![], fix: Some("turn-off".into()) }, mods: vec![m.id.clone()] });
            }
            for f in m.findings.iter().filter(|f| f.level == Level::Broken) {
                out.push(Issue { finding: f.clone(), mods: vec![m.id.clone()] });
            }
        }
        Ok(out)
    }

    pub fn play(&self, vanilla: bool) -> Result<()> {
        if self.game.running() { bail!("The game is already open"); }
        let _op = self.op.lock();
        let tell = |t: &str| (self.emit)("play", json!({"text": t}));
        tell(if vanilla { "Setting mods aside" } else { "Applying your mods" });
        self.game.tool("os_mods.py", &[if vanilla { "vanilla" } else { "apply" }], |l| if l.contains("translating") { tell("Building a mod's code (first time only)") })?;
        tell("Starting the game");
        let exe = self.game.root.join("OpenSmash.exe");
        let mut c = std::process::Command::new(&exe);
        c.arg("--play").current_dir(&self.game.root);
        c.spawn().with_context(|| "OpenSmash.exe wouldn't start".to_string())?;
        Ok(())
    }
}

pub fn write_extras(dir: &Path, rows: &[(usize, i64)]) -> Result<()> {
    let f = dir.join("ui").join("param").join("database");
    std::fs::create_dir_all(&f)?;
    std::fs::write(f.join("ui_chara_db.prcxml"), prcx::color_patch(rows))?;
    std::fs::write(dir.join("info.toml"), format!("display_name = \"{EXTRAS}\"\nauthors = \"Smash Locker\"\nversion = \"1\"\ncategory = \"UI\"\ndescription = \"Lets the select screen offer the extra costumes your mods use. Smash Locker writes this by itself.\"\n"))?;
    Ok(())
}

fn rename_all(m: &mut Manifest, s: &mut State, renames: &[(String, String)]) {
    let got: Vec<(String, Value, Option<ModState>, Option<Update>)> = renames.iter().map(|(a, b)| {
        let e = m.entry(a).cloned().unwrap_or(json!({"enabled": false}));
        m.remove(a);
        (b.clone(), e, s.mods.remove(a), s.updates.remove(a))
    }).collect();
    for (b, e, st, up) in got {
        m.add(&b, e);
        let mut st = st.unwrap_or_default();
        st.numbered = true;
        s.mods.insert(b.clone(), st);
        if let Some(u) = up { s.updates.insert(b, u); }
    }
    for p in &mut s.presets {
        for n in &mut p.mods { if let Some(r) = renames.iter().find(|r| &r.0 == n) { *n = r.1.clone(); } }
    }
}

/// The folder again as hard links, some of it under other names.
pub fn link_tree(src: &Path, dest: &Path, name: &dyn Fn(&str) -> Option<String>) -> Result<()> {
    for entry in walkdir::WalkDir::new(src) {
        let e = entry?;
        if !e.file_type().is_file() { continue; }
        let rel = e.path().strip_prefix(src)?.to_string_lossy().replace('\\', "/");
        edit::link(e.path(), &dest.join(name(&rel).unwrap_or(rel)))?;
    }
    Ok(())
}
