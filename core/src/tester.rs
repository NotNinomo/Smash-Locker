//! Test launches: which costumes to look at, running them behind whatever the player does, and finding the mod that
//! breaks a set.
use crate::{boot::{self, Outcome, Pick, Plan}, manifest::Manifest, ops::{Locker, EXTRAS}, scan::{Part, Scan}, state::{now, TestNote}};
use anyhow::{anyhow, Result};
use parking_lot::{Condvar, Mutex};
use serde_json::json;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct Tester {
    l: Arc<Locker>,
    line: Mutex<VecDeque<Vec<String>>>,
    wake: Condvar,
    stop: AtomicBool,
    /// The mods being tested now.
    now: Mutex<Vec<String>>,
}

/// Now and then the game crashes in a test with no mods at all, so one crash proves nothing: it has to come back.
/// Gives the outcome to go by, and how many launches crashed on the way to a good one.
fn surely(mut go: impl FnMut(bool) -> Result<Outcome>) -> Result<(Outcome, usize)> {
    let first = go(false)?;
    if !first.failed() { return Ok((first, 0)); }
    let second = go(true)?;
    if second.failed() { return Ok((second, 2)); }
    // (stopped, or the player's game opened)
    if second.result != "ok" { return Ok((second, 1)); }
    // one of each: the third decides
    let third = go(true)?;
    let n = 1 + third.failed() as usize;
    Ok((third, n))
}

/// The costumes that show what a mod does.
pub fn picks_for(s: &Scan) -> Vec<Pick> {
    let mut v = vec![];
    // (a new character's portraits carry a name of their own, which the test match doesn't know: it's played by the costumes it's built on)
    for f in s.fighters().iter().filter(|f| crate::roster::find(&f.id).is_some()) {
        let slots = if f.skin_slots.is_empty() { &f.slots } else { &f.skin_slots };
        if slots.is_empty() { v.push(Pick { fighter: f.id.clone(), slot: 0 }); }
        for c in slots { v.push(Pick { fighter: f.id.clone(), slot: *c }); }
    }
    v
}

/// One match of a test.
#[derive(Clone, Debug, PartialEq)]
pub struct Match { pub picks: Vec<Pick>, pub stage: Option<String> }

/// What a test of a whole set plays.
pub struct Set {
    /// Which mod has which costume.
    pub picks: Vec<(String, Pick)>,
    pub matches: Vec<Match>,
    /// Costumes that no match gets to.
    pub missed: usize,
}

/// Past this many matches only a mod that hasn't been played yet adds another.
const ENOUGH: usize = 12;

/// Sorts a set into matches so that every mod is played: each one's first costume comes before anyone's second.
fn arrange(mods: &[(String, Vec<Pick>, Option<String>)]) -> Set {
    let mut order: Vec<Pick> = vec![];
    let mut firsts = 0;
    for turn in 0..mods.iter().map(|m| m.1.len()).max().unwrap_or(0) {
        for p in mods.iter().filter_map(|m| m.1.get(turn)) { if !order.contains(p) { order.push(p.clone()); } }
        if turn == 0 { firsts = order.len(); }
    }
    let mut stages: Vec<String> = vec![];
    for s in mods.iter().filter_map(|m| m.2.clone()) { if !stages.contains(&s) { stages.push(s); } }
    // (the matches the first costumes need, and one for each stage, are never left out)
    let needed = boot::matches_for(&order[..firsts]).len().max(stages.len()).max(1);
    let mut groups = boot::matches_for(&order);
    let missed = groups.split_off(groups.len().min(needed.max(ENOUGH))).iter().map(Vec::len).sum();
    while groups.len() < needed { groups.push(vec![]); }
    let matches = groups.into_iter().enumerate().map(|(i, picks)| Match { picks, stage: stages.get(i).cloned() }).collect();
    Set { picks: mods.iter().flat_map(|m| m.1.iter().map(|p| (m.0.clone(), p.clone()))).collect(), matches, missed }
}

/// The matches that play everything that's on, the mods that look bad first.
pub fn plan(l: &Locker) -> Result<Set> {
    let mut v = vec![];
    for n in Manifest::load(&l.game)?.active().into_iter().filter(|n| n != EXTRAS) {
        let k = l.look(&n)?;
        let failed = l.state.lock().mods.get(&n).and_then(|m| m.test.as_ref()).map_or(false, |t| t.result != "ok");
        v.push((!(failed || crate::check::verdict(&k.findings) == "broken"), (n, picks_for(&k.scan), stage_for(&k.scan))));
    }
    v.sort_by_key(|x| x.0);
    Ok(arrange(&v.into_iter().map(|x| x.1).collect::<Vec<_>>()))
}

fn stage_for(s: &Scan) -> Option<String> {
    let mut v: Vec<&str> = s.files.iter().filter(|f| f.part == Part::Stage).filter_map(|f| f.path.split('/').nth(1)).filter(|n| !matches!(*n, "common" | "resultstage")).collect();
    v.dedup();
    let one = v.first()?;
    // (the names the menus know most stages by are their folders'; these differ)
    Some(match *one { "battlefield" => "battle_field", "battlefield_s" => "battle_field_s", "battlefield_l" => "battle_field_l", x => x }.to_string())
}

impl Tester {
    pub fn start(l: Arc<Locker>) -> Arc<Tester> {
        let t = Arc::new(Tester { l, line: Default::default(), wake: Condvar::new(), stop: AtomicBool::new(false), now: Default::default() });
        let u = t.clone();
        std::thread::spawn(move || u.work());
        t
    }

    pub fn ask(&self, mods: Vec<String>) {
        let mut q = self.line.lock();
        for m in mods { if !q.iter().flatten().any(|x| *x == m) && !self.now.lock().contains(&m) { q.push_back(vec![m]); } }
        self.wake.notify_all();
        drop(q);
        self.tell(None);
    }

    pub fn cancel(&self) {
        self.line.lock().clear();
        self.stop.store(true, Ordering::Relaxed);
        self.tell(None);
    }

    pub fn waiting(&self) -> serde_json::Value {
        json!({"now": *self.now.lock(), "next": self.line.lock().iter().flatten().collect::<Vec<_>>()})
    }

    fn tell(&self, step: Option<&str>) {
        let mut v = self.waiting();
        v["step"] = json!(step);
        (self.l.emit)("test", v);
    }

    fn work(&self) {
        loop {
            let job = {
                let mut q = self.line.lock();
                loop {
                    if !self.l.game.running() { if let Some(j) = q.pop_front() { break j; } }
                    self.wake.wait_for(&mut q, Duration::from_secs(3));
                }
            };
            self.stop.store(false, Ordering::Relaxed);
            *self.now.lock() = job.clone();
            for m in &job {
                if let Err(e) = self.one(m) { self.l.toast("bad", format!("The test launch couldn't run: {e:#}")); }
            }
            self.now.lock().clear();
            self.tell(None);
        }
    }

    /// The folders a test needs: these mods, strongest first, whatever adds the fighters they're for, and the select-screen
    /// patch when extra costumes are among them.
    fn folders(&self, mods: &[String]) -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = mods.iter().chain(&self.l.under(mods)).map(|m| (m.clone(), self.l.folder(m))).collect();
        let x = self.l.folder(EXTRAS);
        if x.is_dir() { v.push((EXTRAS.into(), x)); }
        v
    }

    fn boot(&self, mods: &[String], picks: Vec<Pick>, stage: Option<String>) -> Result<(Outcome, usize)> {
        let plan = Plan { mods: self.folders(mods), picks, stage, frames: 360 };
        surely(|again| boot::run(&self.l.game, &plan, &self.stop, &|s| self.tell(Some(&if again { format!("{s}, once more to be sure") } else { s.to_string() }))))
    }

    /// One mod by itself, in as many matches as its costumes need.
    fn one(&self, name: &str) -> Result<()> {
        if !self.l.folder(name).is_dir() { return Ok(()); }
        self.tell(Some("Getting ready"));
        let s = self.l.look(name)?.scan.clone();
        let picks = picks_for(&s);
        let groups = if picks.is_empty() { vec![vec![]] } else { boot::matches_for(&picks) };
        let mut note = TestNote { result: "ok".into(), when: now(), stamp: s.stamp, ..Default::default() };
        // (each group is half a minute: six cover twenty-four costumes)
        note.left = groups.iter().skip(6).map(Vec::len).sum();
        for (i, g) in groups.iter().take(6).enumerate() {
            let (o, crashes) = self.boot(&[name.to_string()], g.clone(), stage_for(&s))?;
            if matches!(o.result.as_str(), "stopped" | "busy") {
                if o.result == "busy" { self.line.lock().push_back(vec![name.to_string()]); }
                return Ok(());
            }
            note.seconds += o.seconds;
            note.picks.extend(g.iter().cloned());
            let dir = self.l.game.locker().join("shots");
            let id = format!("{:010x}_{i}", crate::hash::hash40(name));
            note.shots.extend(boot::keep_shots(&o, &dir, &id).into_iter().filter_map(|p| Some(p.file_name()?.to_string_lossy().to_string())));
            if o.failed() { note.result = o.result; note.detail = o.detail; break; }
            if crashes > 0 { note.detail = "One launch crashed and the next two didn't. The game does that without mods too, so it's likely not this one.".into(); }
        }
        let ok = note.result == "ok";
        {
            let mut st = self.l.state.lock();
            st.mods.entry(name.into()).or_default().test = Some(note.clone());
            st.save(&self.l.game)?;
        }
        self.l.changed();
        (self.l.emit)("tested", json!({"mod": name, "ok": ok, "title": self.l.label(name), "detail": note.detail}));
        Ok(())
    }

    /// Runs the whole set as it would be played, and when it breaks, halves it until the mod that does it is left.
    pub fn hunt(&self, stop: &AtomicBool) -> Result<serde_json::Value> {
        let l = &self.l;
        let active: Vec<String> = Manifest::load(&l.game)?.active().into_iter().filter(|n| n != EXTRAS).collect();
        if active.is_empty() { return Ok(json!({"result": "ok", "mods": [], "runs": 0})); }
        let mut runs = 0;
        let mut go = |mods: &[String], m: Match, what: &str| -> Result<Outcome> {
            runs += 1;
            (l.emit)("hunt", json!({"run": runs, "mods": mods, "text": what}));
            let plan = Plan { mods: self.folders(mods), picks: m.picks, stage: m.stage, frames: 300 };
            let (o, _) = surely(|again| {
                if again { runs += 1; }
                let n = runs;
                boot::run(&l.game, &plan, stop, &|s| (l.emit)("hunt", json!({"run": n, "mods": mods, "text": what, "step": if again { format!("{s}, once more to be sure") } else { s.to_string() }})))
            })?;
            if o.result == "stopped" { return Err(anyhow!("Stopped")); }
            if o.result == "busy" { return Err(anyhow!("{}", o.detail)); }
            Ok(o)
        };
        let set = plan(l)?;
        let mut broke = None;
        for (i, m) in set.matches.iter().enumerate() {
            let o = go(&active, m.clone(), &format!("Playing with every mod on, match {} of {}", i + 1, set.matches.len()))?;
            if o.failed() { broke = Some((m.clone(), o)); break; }
        }
        let Some((bad, first)) = broke else { return Ok(json!({"result": "ok", "mods": [], "runs": set.matches.len(), "missed": set.missed})) };
        // (the same match again, less the costumes of mods that sit this one out)
        let of = |mods: &[String]| -> Match {
            let v: Vec<Pick> = bad.picks.iter().filter(|p| set.picks.iter().any(|(m, q)| q == *p && mods.contains(m))).cloned().collect();
            // (with none of them left, only costumes the game has itself)
            Match { picks: if v.is_empty() { bad.picks.iter().filter(|p| p.slot < 8).cloned().collect() } else { v }, stage: bad.stage.clone() }
        };
        if let Some(m) = first.plugin.as_ref().and_then(|p| active.iter().find(|a| p.contains(a.as_str()) || a.contains(p.as_str()))) {
            let rest: Vec<String> = active.iter().filter(|a| *a != m).cloned().collect();
            let o = go(&rest, of(&rest), "Playing without the mod its crash report names")?;
            if !o.failed() { return Ok(json!({"result": "found", "mods": [m], "detail": first.detail, "runs": runs})); }
        }
        let mut left = active.clone();
        while left.len() > 1 {
            let half = left.len() / 2;
            let (a, b) = (left[..half].to_vec(), left[half..].to_vec());
            if go(&a, of(&a), &format!("Narrowing it down: {} mods left", left.len()))?.failed() { left = a; continue; }
            if go(&b, of(&b), &format!("Narrowing it down: {} mods left", left.len()))?.failed() { left = b; continue; }
            // (neither half breaks alone: it takes some of both)
            return Ok(json!({"result": "together", "mods": left, "detail": first.detail, "runs": runs}));
        }
        if go(&[], of(&[]), "Playing with no mods, to be sure")?.failed() {
            return Ok(json!({"result": "game", "mods": [], "detail": "The game breaks without any mods too, so it isn't one of them.", "runs": runs}));
        }
        Ok(json!({"result": "found", "mods": left, "detail": first.detail, "runs": runs}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(f: &str, s: u16) -> Pick { Pick { fighter: f.into(), slot: s } }

    #[test]
    fn every_mod_is_played() {
        // (a pack with eight added costumes used to push the last mod past the end of the test)
        let mut mods: Vec<(String, Vec<Pick>, Option<String>)> = vec![("shadow".into(), (66..74).map(|c| p("sonic", c)).collect(), None)];
        for i in 0..70u16 { mods.push((format!("m{i}"), (0..8).map(|c| p(&format!("f{i}"), c)).collect(), None)); }
        mods.push(("stage".into(), vec![], Some("end".into())));
        mods.push(("last".into(), vec![p("luigi", 0)], None));
        let s = arrange(&mods);
        for m in mods.iter().filter(|m| !m.1.is_empty()) { assert!(s.matches.iter().any(|g| m.1.iter().any(|x| g.picks.contains(x))), "{} isn't played", m.0); }
        assert!(s.matches.iter().any(|g| g.stage.as_deref() == Some("end")));
        let played: usize = s.matches.iter().map(|g| g.picks.len()).sum();
        assert_eq!(played + s.missed, 8 + 70 * 8 + 1);
        assert!(s.missed > 0);
    }

    #[test]
    fn one_crash_proves_nothing() {
        let run = |v: &[&str]| { let mut i = 0; let r = surely(|_| { i += 1; Ok(Outcome { result: v[i - 1].into(), ..Default::default() }) }).unwrap(); (r.0.result, r.1, i) };
        assert_eq!(run(&["ok"]), ("ok".into(), 0, 1));
        assert_eq!(run(&["crashed", "crashed"]), ("crashed".into(), 2, 2));
        assert_eq!(run(&["crashed", "ok", "ok"]), ("ok".into(), 1, 3));
        assert_eq!(run(&["crashed", "ok", "froze"]), ("froze".into(), 2, 3));
        assert_eq!(run(&["crashed", "stopped"]), ("stopped".into(), 1, 2));
    }

    #[test]
    fn small_sets_are_played_whole() {
        let s = arrange(&[("a".into(), vec![p("sonic", 0)], None), ("b".into(), vec![p("sonic", 0), p("luigi", 8)], None), ("c".into(), vec![p("luigi", 0)], None)]);
        assert_eq!(s.missed, 0);
        assert_eq!(s.matches.iter().map(|g| g.picks.len()).sum::<usize>(), 3);
        assert_eq!(arrange(&[("ui".into(), vec![], None)]).matches, vec![Match { picks: vec![], stage: None }]);
    }
}
