//! Installing many mods at once: downloads side by side, unpacking side by side, one failure stopping nothing else.
use crate::{check::{self, Finding}, edit::{Edit, Move}, gb, install::{self, safe_name}, manifest::Manifest, ops::Locker, roster, scan::{self, FighterUse, PartUse}, state::{now, ModState, Update}};
use anyhow::{anyhow, bail, Result};
use md5::Digest;
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub fighter: String,
    pub name: String,
    pub slot: u16,
    /// The mod that is there, and its title.
    pub by: String,
    pub title: String,
    pub suggest: u16,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub key: usize,
    pub title: String,
    pub leaf: String,
    pub summary: String,
    pub fighters: Vec<FighterUse>,
    pub parts: Vec<PartUse>,
    pub findings: Vec<Finding>,
    pub verdict: String,
    pub online: check::Online,
    pub size: u64,
    pub previews: usize,
    pub plugins: Vec<String>,
    /// The fighter it adds.
    pub adds: Option<scan::Added>,
    /// Another candidate that changes the same files: only one of them makes sense.
    pub instead_of: Option<usize>,
    pub taken: Vec<Taken>,
    /// The installed mod it takes the place of.
    pub replaces: Option<String>,
    pub on: bool,
    pub enable: bool,
    pub edit: Edit,
    #[serde(skip)]
    pub root: PathBuf,
    #[serde(skip)]
    pub preview_paths: Vec<PathBuf>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub image: Option<String>,
    pub author: String,
    /// "look" | "pick" | "queued" | "download" | "paused" | "wait" | "unpack" | "check" | "review" | "install" | "done" | "failed" | "stopped"
    pub stage: String,
    pub got: u64,
    pub total: u64,
    pub speed: u64,
    pub error: Option<String>,
    pub files: Vec<gb::File>,
    pub candidates: Vec<Candidate>,
    pub installed: Vec<String>,
    pub gb: Option<u64>,
    pub file: Option<gb::File>,
    #[serde(skip)]
    pub category: String,
    #[serde(skip)]
    pub source: Option<PathBuf>,
    /// The mods this download is a newer version of.
    #[serde(skip)]
    pub updates: Vec<String>,
    #[serde(skip)]
    pub quiet: bool,
    #[serde(skip)]
    pub want: Option<Value>,
}

#[derive(Default)]
struct Inner {
    items: Vec<Item>,
    next: u64,
    stops: HashMap<u64, Arc<AtomicBool>>,
}

impl Inner {
    fn cancelled(&self, id: u64) -> bool {
        self.stops.get(&id).is_some_and(|s| s.load(Ordering::Relaxed))
    }

    fn available(&self, item: &Item, stage: &str) -> bool {
        if item.stage != stage || self.stops.contains_key(&item.id) { return false; }
        // Multiple pasted URLs can resolve to the same partial file.
        if stage == "queued" {
            if let Some(file) = &item.file {
                return !self.items.iter().any(|other| other.id != item.id
                    && other.file.as_ref().is_some_and(|f| f.id == file.id)
                    && (self.stops.contains_key(&other.id) || matches!(other.stage.as_str(),
                        "wait" | "review" | "install" | "paused")));
            }
        }
        true
    }
}

pub struct Queue {
    l: Arc<Locker>,
    q: Mutex<Inner>,
    wake: Condvar,
    told: Mutex<Instant>,
    pub after: Mutex<Option<Box<dyn Fn(&[String]) + Send + Sync>>>,
    /// Held while a job's costumes are being given out.
    seating: Mutex<()>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub key: usize,
    pub on: bool,
    pub enable: bool,
    pub edit: Edit,
}

impl Queue {
    pub fn start(l: Arc<Locker>) -> Arc<Queue> {
        let q = Arc::new(Queue { l, q: Default::default(), wake: Condvar::new(), told: Mutex::new(Instant::now()), after: Mutex::new(None), seating: Mutex::new(()) });
        for i in 0..6 {
            let q = q.clone();
            std::thread::spawn(move || q.lane(i, "queued", |q, id| q.download(id)));
        }
        for i in 0..3 {
            let q = q.clone();
            std::thread::spawn(move || q.lane(i, "wait", |q, id| q.unpack(id)));
        }
        for i in 0..4 {
            let q = q.clone();
            std::thread::spawn(move || q.lane(i, "look", |q, id| q.lookup(id)));
        }
        q
    }

    pub fn idle(&self) -> bool {
        self.q.lock().stops.is_empty()
    }

    pub fn list(&self) -> Vec<Item> {
        self.q.lock().items.clone()
    }

    fn tell(&self, now: bool) {
        let mut t = self.told.lock();
        if now || t.elapsed() > Duration::from_millis(120) {
            *t = Instant::now();
            // Serialize in order, without cloning private paths and entire shared packs.
            let payload = serde_json::to_value(&self.q.lock().items).unwrap_or_default();
            (self.l.emit)("queue", payload);
        }
    }

    fn set(&self, id: u64, f: impl FnOnce(&mut Item)) {
        { let mut q = self.q.lock(); if !q.cancelled(id) { if let Some(i) = q.items.iter_mut().find(|i| i.id == id) { f(i); } } }
        self.wake.notify_all();
        self.tell(true);
    }
    fn item(&self, id: u64) -> Option<Item> {
        self.q.lock().items.iter().find(|i| i.id == id).cloned()
    }

    fn lane(self: Arc<Self>, n: usize, stage: &str, work: impl Fn(&Arc<Queue>, u64) -> Result<()>) {
        loop {
            let (id, stop) = {
                let mut q = self.q.lock();
                loop {
                    let room = stage != "queued" || n < self.l.state.lock().settings.downloads.clamp(1, 6);
                    if let Some(at) = q.items.iter().position(|i| room && q.available(i, stage)) {
                        let i = &mut q.items[at];
                        i.stage = match stage { "queued" => "download", "wait" => "unpack", _ => "looking" }.into();
                        i.error = None;
                        let id = i.id;
                        let stop = Arc::new(AtomicBool::new(false));
                        q.stops.insert(id, stop.clone());
                        break (id, stop);
                    }
                    self.wake.wait_for(&mut q, Duration::from_secs(2));
                }
            };
            self.tell(true);
            let went = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&self, id))).unwrap_or_else(|_| Err(anyhow!("something in this file broke the installer. The other mods carry on")));
            let mut q = self.q.lock();
            if let Some(pos) = q.items.iter().position(|i| i.id == id && i.stage == "stopped") {
                let item = q.items[pos].clone();
                drop(q);
                self.sweep(&item, true);
                q = self.q.lock();
                q.items.retain(|i| i.id != id);
            } else if let Err(e) = went {
                if !stop.load(Ordering::Relaxed) {
                    if let Some(i) = q.items.iter_mut().find(|i| i.id == id) {
                        if i.stage != "review" { i.stage = "failed".into(); }
                        i.error = Some(check::cap(&format!("{e:#}")));
                        i.speed = 0;
                    }
                }
            }
            q.stops.remove(&id);
            drop(q);
            self.wake.notify_all();
            self.tell(true);
        }
    }

    /// Adds files, folders and links, each a job of its own. Returns how many it took.
    pub fn add(&self, things: &[String]) -> usize {
        let mut n = 0;
        for t in things.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            let mut item = Item { stage: "look".into(), ..Default::default() };
            if let Some((id, file)) = gb::link(t) {
                item.title = "Looking it up".into();
                item.gb = Some(id);
                item.file = file.map(|f| gb::File { id: f, ..Default::default() });
            } else if let Some(code) = t.strip_prefix("WSPACK1:") {
                if let Ok(v) = unpack_code(code) { n += self.add_pack(&v); }
                continue;
            } else {
                let p = PathBuf::from(t.trim_matches('"'));
                if !p.exists() { continue; }
                if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("wsmodpack") || e.eq_ignore_ascii_case("json")) {
                    if let Ok(v) = std::fs::read(&p).map_err(anyhow::Error::from).and_then(|d| Ok(serde_json::from_slice::<Value>(d.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&d))?)) { n += self.add_pack(&v); }
                    continue;
                }
                item.title = if p.is_dir() { p.file_name() } else { p.file_stem() }.map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                item.source = Some(p);
                item.stage = "wait".into();
            }
            self.push(item);
            n += 1;
        }
        n
    }

    fn push(&self, mut item: Item) -> u64 {
        let id = { let mut q = self.q.lock(); q.next += 1; item.id = q.next; let id = item.id; q.items.push(item); id };
        self.wake.notify_all();
        self.tell(true);
        id
    }

    /// The mods of a shared list that aren't here yet.
    fn add_pack(&self, v: &Value) -> usize {
        let mut n = 0;
        let have: HashSet<(u64, u64)> = Manifest::load(&self.l.game).map(|m| m.order().iter().filter_map(|x| { let e = m.entry(x)?; Some((num(&e["gamebanana"])?, num(&e["file_id"])?)) }).collect()).unwrap_or_default();
        let mut seen = HashSet::new();
        for m in v["mods"].as_array().into_iter().flatten() {
            let (Some(id), file) = (num(&m["gamebanana"]), num(&m["file_id"])) else { continue };
            // (a pack's mods can all come from one download)
            if file.map_or(false, |f| have.contains(&(id, f))) || !seen.insert((id, file)) { continue; }
            self.push(Item { stage: "look".into(), title: m["title"].as_str().unwrap_or("").into(), gb: Some(id), file: file.map(|f| gb::File { id: f, ..Default::default() }), want: Some(v["mods"].clone()), ..Default::default() });
            n += 1;
        }
        n
    }

    /// A download of one named file, from the browse page or an update.
    pub fn add_file(&self, card: &gb::Card, file: &gb::File, updates: Vec<String>) {
        if self.q.lock().items.iter().any(|i| i.file.as_ref().map(|f| f.id) == Some(file.id) && !matches!(i.stage.as_str(), "done" | "failed" | "stopped")) { return; }
        self.push(Item { stage: "queued".into(), title: card.name.clone(), author: card.author.clone(), category: card.category.clone(), image: card.images.first().map(|i| i.medium.clone()), gb: Some(card.id),
            total: file.size, file: Some(file.clone()), updates, ..Default::default() });
    }

    fn lookup(&self, id: u64) -> Result<()> {
        let it = self.item(id).ok_or(anyhow!("gone"))?;
        let d = gb::detail(it.gb.ok_or(anyhow!("it has no page"))?)?;
        let live: Vec<gb::File> = d.files.iter().filter(|f| !f.archived).cloned().collect();
        let want = it.file.as_ref().and_then(|w| d.files.iter().find(|f| f.id == w.id)).cloned();
        let gone = it.file.is_some() && want.is_none();
        self.set(id, |i| {
            i.title = d.card.name.clone(); i.author = d.card.author.clone(); i.category = d.card.category.clone(); i.image = d.card.images.first().map(|x| x.medium.clone());
            i.file = want.or_else(|| (live.len() == 1 && !gone).then(|| live[0].clone()));
            i.total = i.file.as_ref().map_or(0, |f| f.size);
            i.stage = if i.file.is_some() { "queued" } else if live.is_empty() { "failed" } else { "pick" }.into();
            if live.is_empty() && i.file.is_none() { i.error = Some("That page has no files to download.".into()); }
            i.files = live;
        });
        Ok(())
    }

    /// Which of a page's files to get.
    pub fn pick(&self, id: u64, files: &[u64]) {
        let mut q = self.q.lock();
        let Some(item) = q.items.iter_mut().find(|i| i.id == id && i.stage == "pick") else { return };
        let it = item.clone();
        let mut chosen = it.files.iter().filter(|f| files.contains(&f.id)).cloned();
        let Some(first) = chosen.next() else { return };
        item.total = first.size;
        item.file = Some(first);
        item.stage = "queued".into();
        item.files.clear();
        drop(q);
        self.wake.notify_all();
        self.tell(true);
        for f in chosen {
            self.push(Item { id: 0, stage: "queued".into(), total: f.size, file: Some(f), files: vec![], ..it.clone() });
        }
    }

    pub fn act(&self, id: u64, what: &str) {
        let mut q = self.q.lock();
        let Some(pos) = q.items.iter().position(|i| i.id == id) else { return };
        let worker = q.stops.get(&id).cloned();
        let i = &mut q.items[pos];
        match (what, i.stage.as_str()) {
            ("pause", "download" | "queued") => {
                if let Some(s) = worker { s.store(true, Ordering::Relaxed); }
                i.stage = "paused".into();
                i.speed = 0;
            }
            ("resume", "paused") | ("retry", "failed") => {
                i.stage = if i.source.is_some() { "wait" } else if i.file.as_ref().is_some_and(|f| !f.url.is_empty()) { "queued" } else { "look" }.into();
                i.error = None;
                i.candidates.clear();
            }
            ("cancel" | "drop", "install" | "stopped") => return,
            ("cancel" | "drop", _) => {
                if let Some(s) = worker {
                    s.store(true, Ordering::Relaxed);
                    i.stage = "stopped".into();
                } else {
                    let item = q.items.remove(pos);
                    drop(q);
                    self.sweep(&item, true);
                    self.wake.notify_all();
                    self.tell(true);
                    return;
                }
            }
            _ => return,
        }
        drop(q);
        self.wake.notify_all();
        self.tell(true);
    }

    pub fn clear_done(&self) {
        self.q.lock().items.retain(|i| i.stage != "done");
        self.tell(true);
    }

    fn sweep(&self, it: &Item, download: bool) {
        let _ = crate::boot::remove_tree(&install::staging(&self.l.game).join(it.id.to_string()));
        if download && it.gb.is_some() {
            if let Some(f) = &it.file {
                let q = self.q.lock();
                if q.items.iter().any(|i| i.id != it.id && i.stage != "done" && i.file.as_ref().is_some_and(|other| other.id == f.id)) { return; }
                let p = self.dl_path(f); let _ = std::fs::remove_file(p.with_extension("part")); let _ = std::fs::remove_file(p); }
        }
    }

    fn dl_path(&self, f: &gb::File) -> PathBuf {
        self.l.game.locker().join("downloads").join(format!("{}_{}", f.id, safe_name(&f.name)))
    }

    fn stop_of(&self, id: u64) -> Arc<AtomicBool> {
        self.q.lock().stops.get(&id).cloned().unwrap_or_default()
    }

    fn download(&self, id: u64) -> Result<()> {
        let it = self.item(id).ok_or(anyhow!("gone"))?;
        let f = it.file.clone().ok_or(anyhow!("no file was picked"))?;
        if !f.clean { bail!("GameBanana's virus scan didn't pass {}, so it wasn't downloaded", f.name); }
        if !gb::is_ours(&f.url) { bail!("its download link isn't GameBanana's"); }
        let to = self.dl_path(&f);
        let part = to.with_extension("part");
        let free = crate::game::free_bytes(&self.l.game.root);
        if free < f.size.saturating_mul(3) + (1 << 30) { bail!("there isn't room for it: {} GB free", free >> 30); }
        let stop = self.stop_of(id);
        if !to.is_file() {
            let mut tries = 0;
            loop {
                match self.fetch(id, &f, &part, &stop) {
                    Ok(()) => break,
                    Err(e) if stop.load(Ordering::Relaxed) => return Err(e),
                    Err(e) => { tries += 1; if tries > 4 { return Err(e); } std::thread::sleep(Duration::from_millis(700 << tries)); }
                }
            }
        }
        if stop.load(Ordering::Relaxed) { bail!("stopped"); }
        let file = if to.is_file() { &to } else { &part };
        if f.size > 0 && std::fs::metadata(file)?.len() != f.size {
            std::fs::remove_file(file)?;
            bail!("The downloaded file has the wrong size. Try again");
        }
        if !f.md5.is_empty() {
            let mut h = md5::Md5::new();
            std::io::copy(&mut std::fs::File::open(file)?, &mut h)?;
            if !hex::encode(h.finalize()).eq_ignore_ascii_case(&f.md5) {
                std::fs::remove_file(file)?;
                bail!("The download failed its checksum. Try again");
            }
        }
        if file == &part { std::fs::rename(&part, &to)?; }
        self.set(id, |i| { i.stage = "wait".into(); i.source = Some(to); i.speed = 0; i.got = i.total; });
        Ok(())
    }

    fn fetch(&self, id: u64, f: &gb::File, part: &Path, stop: &AtomicBool) -> Result<()> {
        let mut at = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        if at > 0 && at == f.size { return Ok(()); }
        if f.size > 0 && at > f.size { let _ = std::fs::remove_file(part); at = 0; }
        let mut r = gb::http().get(&f.url);
        if at > 0 { r = r.set("Range", &format!("bytes={at}-")); }
        let r = r.call().map_err(|_| anyhow!("the download stopped: GameBanana can't be reached"))?;
        if at > 0 && r.status() != 206 { at = 0; }
        let mut out = std::fs::OpenOptions::new().create(true).write(true).append(at > 0).truncate(at == 0).open(part)?;
        let mut body = r.into_reader();
        let mut buf = vec![0u8; 1 << 17];
        let (mut t, mut since) = (Instant::now(), 0u64);
        loop {
            if stop.load(Ordering::Relaxed) { bail!("stopped"); }
            let n = body.read(&mut buf).map_err(|_| anyhow!("the connection dropped"))?;
            if n == 0 { break; }
            if f.size > 0 && at.saturating_add(n as u64) > f.size {
                bail!("GameBanana sent more data than the listed file size");
            }
            out.write_all(&buf[..n])?;
            at += n as u64;
            since += n as u64;
            if t.elapsed() > Duration::from_millis(400) {
                let v = (since as f64 / t.elapsed().as_secs_f64()) as u64;
                let mut q = self.q.lock();
                if let Some(i) = q.items.iter_mut().find(|i| i.id == id && i.stage == "download") { i.got = at; i.speed = if i.speed == 0 { v } else { (i.speed * 2 + v) / 3 }; }
                drop(q);
                self.tell(false);
                t = Instant::now();
                since = 0;
            }
        }
        if f.size > 0 && at < f.size { bail!("the connection dropped"); }
        Ok(())
    }

    fn unpack(&self, id: u64) -> Result<()> {
        let it = self.item(id).ok_or(anyhow!("gone"))?;
        let src = it.source.clone().ok_or(anyhow!("there's no file"))?;
        let top = install::staging(&self.l.game).join(id.to_string());
        crate::boot::remove_tree(&top)?;
        let stop = self.stop_of(id);
        self.set(id, |i| { i.got = 0; i.total = 0; });
        let tell = |d: u64, t: u64| {
            { let mut q = self.q.lock(); if let Some(i) = q.items.iter_mut().find(|i| i.id == id) { i.got = d; i.total = t; } }
            self.tell(false);
        };
        let w = install::Watch { stop: &stop, done: AtomicU64::new(0), tell: &tell };
        if src.is_dir() { install::copy_dir(&src, &top.join("m"), &w)? } else { install::unpack(&src, &top.join("m"), &w)? }
        self.set(id, |i| i.stage = "check".into());
        install::tidy(&top);
        let found = install::find(&top.join("m"))?;
        let arc = self.l.arc();
        let many = found.len() > 1;
        let m = Manifest::load(&self.l.game)?;
        let md5 = it.file.as_ref().map(|f| f.md5.clone()).filter(|x| !x.is_empty());
        let mut files: Vec<(usize, HashSet<String>)> = vec![];
        let added = self.l.look_added()?;
        let mut cands: Vec<Candidate> = vec![];
        for (key, f) in found.iter().enumerate() {
            let s = scan::scan(&f.root)?;
            let findings = check::over_added(check::check(&s, arc.as_deref()), &s, &added);
            let mine: HashSet<String> = s.files.iter().map(|x| x.path.clone()).collect();
            // (a pack's choices change mostly the same files: one of them is on, the rest are there to pick)
            let instead_of = files.iter().find(|(_, o)| !mine.is_empty() && mine.intersection(o).count() * 2 >= mine.len()).map(|x| x.0);
            let leaf = if !many && (f.leaf.len() < 3 || matches!(f.leaf.to_lowercase().as_str(), "mod" | "mods" | "romfs" | "ultimate" | "contents" | "files")) { it.title.clone() } else { f.leaf.clone() };
            let title = if !s.info.display_name.is_empty() && (many || it.gb.is_none()) { s.info.display_name.clone() } else if many { crate::ops::nice(&leaf) } else if it.gb.is_some() { it.title.clone() } else { crate::ops::nice(&leaf) };
            let label = self.folder_label(&it, many, &leaf);
            // the same thing again, or an update of it
            let replaces = m.order().into_iter().find(|n| {
                let e = m.entry(n).unwrap();
                let same = md5.is_some() && e["md5"].as_str().map(|x| x.to_lowercase()) == md5;
                (same && n.ends_with(&label)) || (it.updates.contains(n) && (!many || nice_leaf(n) == nice_leaf(&label)))
            }).or_else(|| (it.updates.len() == 1 && !many).then(|| it.updates[0].clone()));
            let fighters = s.fighters();
            let verdict = check::verdict(&findings).to_string();
            let edit = replaces.as_ref().and_then(|r| self.l.state.lock().mods.get(r).map(|x| x.edit.clone())).or_else(|| wanted_edit(&it, &label)).unwrap_or_default();
            // (an update can come with code the last version hadn't)
            let edit = if s.plugins.is_empty() { edit } else { Edit::default() };
            files.push((key, mine));
            cands.push(Candidate {
                key, title, leaf: label, summary: s.summary(), parts: s.parts(), size: s.size, previews: s.previews.len(), preview_paths: s.previews.clone(), plugins: s.plugins.clone(), adds: s.added.clone(), online: check::online(&s), fighters,
                on: instead_of.is_none(), enable: verdict != "broken" && replaces.as_ref().map_or(true, |r| m.enabled(r)), findings, verdict, instead_of, taken: vec![], replaces, edit, root: f.root.clone(),
            });
        }
        // (one job at a time from here, so that two in a batch aren't offered the same free costume)
        let turn = self.seating.lock();
        let waiting: Vec<Candidate> = self.q.lock().items.iter().filter(|i| i.id != id && matches!(i.stage.as_str(), "review" | "install")).flat_map(|i| i.candidates.iter().cloned()).collect();
        let mut labels = HashMap::new();
        let occupied = self.l.occupied(&mut labels)?;
        seat(&mut cands, &waiting, &occupied, &added, &|x| labels.get(x).cloned().unwrap_or_else(|| x.into()), &|f, c, used| self.l.free_slot(f, c, used));
        let quick = self.l.state.lock().settings.quick_install;
        let plain = it.quiet || quick && cands.iter().all(|c| c.taken.is_empty() && c.instead_of.is_none() && c.verdict != "broken");
        self.set(id, |i| { i.candidates = cands; i.stage = "review".into(); i.got = 0; i.total = 0; });
        drop(turn);
        if plain && !stop.load(Ordering::Relaxed) { self.install(id, None)?; }
        Ok(())
    }

    fn folder_label(&self, it: &Item, many: bool, leaf: &str) -> String {
        let base = safe_name(&it.title);
        if many { format!("{base} - {}", safe_name(leaf)) } else { base }
    }

    /// Puts the chosen mods of a job in place.
    pub fn install(&self, id: u64, choices: Option<Vec<Choice>>) -> Result<Vec<String>> {
        let mut q = self.q.lock();
        let it = q.items.iter_mut().find(|i| i.id == id).ok_or(anyhow!("that job is gone"))?;
        if it.stage != "review" { bail!("it isn't ready to install"); }
        for c in choices.into_iter().flatten() {
            if let Some(x) = it.candidates.iter_mut().find(|x| x.key == c.key) { x.on = c.on; x.enable = c.enable && x.verdict != "broken"; if x.plugins.is_empty() { x.edit = c.edit; } }
        }
        let chosen: Vec<Candidate> = it.candidates.iter().filter(|c| c.on).cloned().collect();
        if chosen.is_empty() { bail!("Pick at least one"); }
        it.stage = "install".into();
        it.error = None;
        let it = it.clone();
        drop(q);
        self.tell(true);
        let went = self.place(&it, &chosen);
        match went {
            Ok(names) => {
                self.sweep(&it, true);
                self.set(id, |i| { i.stage = "done".into(); i.installed = names.clone(); i.candidates.clear(); i.want = None; i.files.clear(); });
                if let Some(f) = &*self.after.lock() { f(&names); }
                Ok(names)
            }
            Err(e) => { self.set(id, |i| { i.stage = "review".into(); i.error = Some(check::cap(&format!("{e:#}"))); }); Err(e) }
        }
    }

    fn place(&self, it: &Item, chosen: &[Candidate]) -> Result<Vec<String>> {
        let l = &self.l;
        let step = l.next_step();
        let bin = format!(".locker/trash/{step}");
        let mods = l.game.mods();
        std::fs::create_dir_all(mods.join(&bin))?;
        let st = l.state.lock().clone();
        let mut names: Vec<String> = vec![];
        let (mut moves, mut after) = (vec![], vec![]);
        for (n, c) in chosen.iter().enumerate() {
            let name = match &c.replaces {
                Some(r) => r.clone(),
                None => { let taken = |x: &str| mods.join(x).exists() || names.iter().any(|y| y.eq_ignore_ascii_case(x)); if taken(&c.leaf) { (2..).map(|k| format!("{} ({k})", c.leaf)).find(|x| !taken(x)).unwrap() } else { c.leaf.clone() } }
            };
            let fresh = format!("{bin}/new{n}");
            let edited = !c.edit.is_none();
            // Keep staging intact for retry if rendering or committing the batch fails.
            crate::ops::link_tree(&c.root, &mods.join(format!("{bin}/src{n}")), &|_| None)?;
            if edited { l.render(&mods.join(format!("{bin}/src{n}")), &c.edit, &mods.join(&fresh))?; }
            if let Some(r) = &c.replaces {
                moves.push((r.clone(), format!("{bin}/old{n}")));
                if let Some(o) = st.mods.get(r).and_then(|s| s.original.clone()) { moves.push((format!(".locker/vault/{o}"), format!("{bin}/oldsrc{n}"))); }
            }
            let mut original = None;
            if edited {
                let o = format!("{name} {step}");
                moves.push((format!("{bin}/src{n}"), format!(".locker/vault/{o}")));
                moves.push((fresh, name.clone()));
                original = Some(o);
            } else {
                moves.push((format!("{bin}/src{n}"), name.clone()));
            }
            let mut e = json!({"enabled": c.enable, "title": c.title});
            if let Some(id) = it.gb {
                let f = it.file.clone().unwrap_or_default();
                e = json!({"enabled": c.enable, "gamebanana": id, "title": it.title, "image": it.image.clone().unwrap_or_default(), "author": it.author, "category": it.category, "file": f.name, "file_id": f.id, "md5": f.md5});
            }
            let had = c.replaces.as_ref().and_then(|r| st.mods.get(r)).cloned();
            after.push((name.clone(), e, ModState { original, edit: c.edit.clone(), test: None, added: now(), numbered: had.as_ref().map_or(false, |h| h.numbered), hushed: vec![] }));
            names.push(name);
        }
        let label = match chosen { [c] if c.replaces.is_some() => format!("Updated {}", c.title), [c] => format!("Installed {}", c.title), _ => format!("Installed {} mods from {}", chosen.len(), it.title) };
        l.commit(step, &label, moves, |m, s| {
            for (n, e, x) in after { m.add(&n, e); s.mods.insert(n.clone(), x); s.updates.remove(&n); }
            Ok(())
        })?;
        Ok(names)
    }

    /// The path of a picture an unpacked mod carries.
    pub fn preview(&self, id: u64, key: usize, n: usize) -> Option<PathBuf> {
        self.candidate(id, key, |c| c.preview_paths.get(n).cloned())
    }
    fn candidate<T>(&self, id: u64, key: usize, get: impl FnOnce(&Candidate) -> Option<T>) -> Option<T> {
        let q = self.q.lock();
        let it = q.items.iter().find(|i| i.id == id)?;
        get(it.candidates.iter().find(|c| c.key == key)?)
    }
    pub fn adds(&self, id: u64, key: usize) -> Option<scan::Added> {
        self.candidate(id, key, |c| c.adds.clone())
    }
    pub fn root(&self, id: u64, key: usize) -> Option<PathBuf> {
        self.candidate(id, key, |c| Some(c.root.clone()))
    }
}

fn num(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str().and_then(|t| t.parse().ok()))
}

fn nice_leaf(n: &str) -> String {
    // ("Name - Fighter_Sonic_v2" and "Name - Fighter_Sonic_v3" are the same mod of a pack)
    n.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect()
}

fn wanted_edit(it: &Item, label: &str) -> Option<Edit> {
    let w = it.want.as_ref()?.as_array()?.iter().find(|m| m["name"].as_str() == Some(label))?;
    serde_json::from_value(w.get("locker_edit")?.clone()).ok()
}

pub fn unpack_code(code: &str) -> Result<Value> {
    use base64::Engine;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(code.trim().trim_end_matches('='))?;
    let mut out = vec![];
    flate2::read::ZlibDecoder::new(&raw[..]).take(16 << 20).read_to_end(&mut out)?;
    Ok(serde_json::from_slice(&out)?)
}

/// The costumes a candidate ends up on if it goes in as offered.
pub fn lands(c: &Candidate) -> Vec<(String, u16)> {
    let e = suggested(c);
    c.fighters.iter().flat_map(|f| f.skin_slots.iter().map(|s| (f.id.clone(), *s))).filter_map(|(f, s)| match e.moves.iter().rev().find(|m| m.fighter == f && m.from == s) { Some(m) => Some((f, m.to?)), None => Some((f, s)) }).collect()
}

/// Finds a free costume for everything that wants one something else has: a mod that's on, one waiting in another job, or
/// one earlier in the same pack that had to move there.
fn seat(cands: &mut [Candidate], waiting: &[Candidate], on: &HashMap<(String, u16), String>, added: &[(String, bool, scan::Added)], label: &dyn Fn(&str) -> String, free: &dyn Fn(&str, u16, &BTreeSet<u16>) -> u16) {
    let mut has: HashMap<(String, u16), (String, String)> = HashMap::new();
    for c in waiting.iter().filter(|c| c.on) { for at in lands(c) { has.entry(at).or_insert((String::new(), c.title.clone())); } }
    for (at, by) in on { has.insert(at.clone(), (by.clone(), label(by))); }
    let own: Vec<(String, u16)> = cands.iter().flat_map(|c| c.fighters.iter().flat_map(|f| f.skin_slots.iter().map(|s| (f.id.clone(), *s)))).collect();
    let mut given: Vec<(String, u16)> = vec![];
    // (a mod with code of its own can't be moved)
    for c in cands.iter_mut().filter(|c| c.plugins.is_empty()) {
        for u in &c.fighters {
            for s in &u.skin_slots {
                // (a skin with an added fighter's number is made to go over that one)
                if added.iter().any(|(_, _, a)| a.has(&u.id, *s) && (*s > 60 || c.fighters.iter().any(|f| f.id == a.id))) { continue; }
                let Some((by, title)) = has.get(&(u.id.clone(), *s)).filter(|b| b.0.is_empty() || Some(&b.0) != c.replaces.as_ref()) else { continue };
                let used: BTreeSet<u16> = has.keys().chain(&own).chain(&given).filter(|k| k.0 == u.id).map(|k| k.1).collect();
                let to = free(&u.id, *s, &used);
                if c.on { given.push((u.id.clone(), to)); }
                c.taken.push(Taken { fighter: u.id.clone(), name: roster::find(&u.id).map_or(u.name.clone(), |x| x.name.into()), slot: *s, by: by.clone(), title: title.clone(), suggest: to });
            }
        }
    }
}

/// Moves a candidate's taken costumes to the free ones offered.
pub fn suggested(c: &Candidate) -> Edit {
    let mut e = c.edit.clone();
    for t in &c.taken { e.moves.push(Move { fighter: t.fighter.clone(), from: t.slot, to: Some(t.suggest) }); }
    e
}

/// Looks for newer files of the mods that came from GameBanana.
pub fn check_updates(l: &Locker) -> Result<usize> {
    let m = Manifest::load(&l.game)?;
    let mine: Vec<(String, u64, u64)> = m.order().into_iter().filter_map(|n| { let e = m.entry(&n)?; Some((n.clone(), num(&e["gamebanana"])?, num(&e["file_id"])?)) }).collect();
    let mut ids: Vec<u64> = mine.iter().map(|x| x.1).collect();
    ids.sort();
    ids.dedup();
    let all = gb::files_of(&ids)?;
    let mut s = l.state.lock();
    s.updates.clear();
    for (n, id, f) in &mine {
        let Some(files) = all.get(id) else { continue };
        let live: Vec<&gb::File> = files.iter().filter(|x| !x.archived).collect();
        // (a page can hold several files side by side: only when the installed one is gone is something newer)
        if live.iter().any(|x| x.id == *f) || live.is_empty() { continue; }
        let newest = live.iter().max_by_key(|x| x.date).unwrap();
        s.updates.insert(n.clone(), Update { file_id: newest.id, file: newest.name.clone(), size: newest.size, date: newest.date, description: newest.description.clone(), ask: live.len() > 1 });
    }
    s.updates_checked = now();
    let n = s.updates.len();
    s.save(&l.game)?;
    drop(s);
    l.changed();
    Ok(n)
}


#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn fast_resume_waits_for_the_previous_writer() {
        let mut q = Inner::default();
        let item = Item { id: 1, stage: "queued".into(), ..Default::default() };
        q.stops.insert(1, Arc::new(AtomicBool::new(true)));
        assert!(q.cancelled(1));
        assert!(!q.available(&item, "queued"));
        q.stops.remove(&1);
        assert!(q.available(&item, "queued"));
    }

    #[test]
    fn duplicate_links_cannot_write_the_same_partial_file() {
        let mut q = Inner::default();
        let job = |id, file| Item { id, stage: "queued".into(), file: Some(gb::File { id: file, ..Default::default() }), ..Default::default() };
        q.items.push(job(1, 3));
        q.stops.insert(1, Default::default());
        assert!(!q.available(&job(2, 3), "queued"));
        assert!(q.available(&job(2, 4), "queued"));
    }
}
