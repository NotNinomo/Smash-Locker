//! What a mod's folder holds, read the way OpenSmash's loader (tools/mods.py mod_files) reads it.
use crate::{roster, slots};
use anyhow::Result;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const TOP: &[&str] = &["fighter", "ui", "sound", "stream;", "prebuilt;", "effect", "stage", "camera", "item", "param", "assist", "boss",
    "enemy", "finding", "pokemon", "spirits", "standard", "common", "menu", "render", "shader", "snapshot", "fighter_pass", "miihat",
    "replay", "sp_enemy"];
const SKIP: &[&str] = &["info.toml", "config.json", "preview.webp", "preview.png", "preview.jpg", "readme.txt", "readme.md"];
pub const PATCHES: &[(&str, &str)] = &[("xmsbt", "msbt"), ("prcx", "prc"), ("prcxml", "prc"), ("stdatx", "stdat"), ("stdatxml", "stdat"),
    ("stprmx", "stprm"), ("stprmxml", "stprm")];
const REGIONS: &[&str] = &["jp_ja", "us_en", "us_fr", "us_es", "eu_en", "eu_fr", "eu_es", "eu_de", "eu_nl", "eu_it", "eu_ru", "kr_ko", "zh_cn", "zh_tw"];

/// The pieces of a mod a player thinks in, and can keep or leave out.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Model,
    Motion,
    Effect,
    Voice,
    Sfx,
    Portrait,
    Victory,
    Names,
    Params,
    Stage,
    Music,
    Menu,
    Item,
    Movie,
    Code,
    Other,
}

impl Part {
    pub fn id(self) -> String {
        serde_json::to_value(self).unwrap().as_str().unwrap().to_string()
    }
    pub fn label(self) -> &'static str {
        match self {
            Part::Model => "Model and textures",
            Part::Motion => "Animations",
            Part::Effect => "Visual effects",
            Part::Voice => "Voice",
            Part::Sfx => "Sound effects",
            Part::Portrait => "Portraits",
            Part::Victory => "Victory screen",
            Part::Names => "Names and text",
            Part::Params => "Gameplay numbers",
            Part::Stage => "Stage",
            Part::Music => "Music",
            Part::Menu => "Menus",
            Part::Item => "Items",
            Part::Movie => "Movies",
            Part::Code => "Code plugin",
            Part::Other => "Other files",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModFile {
    /// Its path in the game, lower case, ("stream:/..." for stream;), region suffix and patch extension as they are.
    pub path: String,
    /// The path of the game file it ends up in: no region suffix, a patch's target extension.
    pub target: String,
    pub region: Option<String>,
    pub is_patch: bool,
    pub rel: String,
    pub full: PathBuf,
    pub size: u64,
    pub part: Part,
    pub fighter: Option<String>,
    pub slot: Option<slots::SlotRef>,
}

#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub folder: PathBuf,
    pub files: Vec<ModFile>,
    pub plugins: Vec<String>,
    /// Files at the mod's top that are neither game files nor ARCropolis': plugin settings, notes.
    pub loose: Vec<String>,
    pub previews: Vec<PathBuf>,
    pub config: Option<std::result::Result<serde_json::Value, String>>,
    pub info: Info,
    pub size: u64,
    /// Changes when any file of the mod does.
    pub stamp: u64,
    /// Its code puts a fighter on the select screen.
    pub adds: bool,
    /// That fighter, when its files say who it is.
    pub added: Option<Added>,
}

/// A fighter a mod adds. It runs on costumes of one of the game's fighters, far past the ones that one shows, with a name
/// and portraits of its own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Added {
    /// What its portraits are called: "shadow" in chara_7_shadow_00.bntx.
    pub id: String,
    pub name: String,
    /// The fighter whose files it runs on.
    pub base: String,
    /// Its costumes there. Portraits count from 0 at the first.
    pub slots: Vec<u16>,
}

impl Added {
    /// The number its portraits use for a costume.
    pub fn portrait(&self, slot: u16) -> u16 { slot.checked_sub(self.slots[0]).unwrap_or(slot) }
    pub fn has(&self, fighter: &str, slot: u16) -> bool { self.base == fighter && self.slots.contains(&slot) }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub display_name: String,
    pub authors: String,
    pub version: String,
    pub description: String,
    pub category: String,
}

pub fn arc_path(rel: &str) -> String {
    let r = rel.replace('\\', "/");
    if let Some(x) = r.strip_prefix("stream;/") {
        return format!("stream:/{x}");
    }
    if let Some(x) = r.strip_prefix("prebuilt;/") {
        return format!("prebuilt:/{x}");
    }
    r
}

fn ext(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    name.rsplit_once('.').map(|x| x.1).unwrap_or("")
}

/// (target path, region, is a patch)
pub fn target_of(path: &str) -> (String, Option<String>, bool) {
    static RX: Lazy<Regex> = Lazy::new(|| Regex::new(r"\+([a-z]{2}_[a-z]{2})(\.[^./]*)$").unwrap());
    let mut p = path.to_string();
    let mut region = None;
    if let Some(m) = RX.captures(path) {
        if REGIONS.contains(&&m[1]) {
            region = Some(m[1].to_string());
            p = format!("{}{}", &path[..m.get(0).unwrap().start()], &m[2]);
        }
    }
    if let Some((_, to)) = PATCHES.iter().find(|(e, _)| *e == ext(&p)) {
        let cut = p.len() - ext(&p).len();
        p.truncate(cut);
        p.push_str(to);
        return (p, region, true);
    }
    (p, region, false)
}

pub fn part_of(path: &str) -> Part {
    let top = path.split('/').next().unwrap_or("");
    match top {
        "fighter" => {
            let mut it = path.split('/').skip(2);
            match it.next() {
                Some("model") => Part::Model,
                Some("motion") => Part::Motion,
                Some("param") => Part::Params,
                Some(c) if c.starts_with('c') && c.len() >= 3 && c[1..].bytes().all(|b| b.is_ascii_digit()) => Part::Model,
                _ if path.starts_with("fighter/common/param") => Part::Params,
                _ => Part::Other,
            }
        }
        "camera" => Part::Victory,
        "effect" => Part::Effect,
        "sound" => {
            if path.starts_with("sound/bank/fighter_voice/") {
                Part::Voice
            } else if path.starts_with("sound/bank/narration/") {
                Part::Voice
            } else {
                Part::Sfx
            }
        }
        "stream:" => {
            if path.contains("/bgm_z") {
                Part::Victory
            } else if path.starts_with("stream:/movie") {
                Part::Movie
            } else {
                Part::Music
            }
        }
        "prebuilt:" => if path.contains("/movie") { Part::Movie } else { Part::Other },
        "ui" => {
            if path.starts_with("ui/message/") {
                Part::Names
            } else if path.starts_with("ui/replace/chara/") || path.starts_with("ui/replace_patch/chara/") {
                Part::Portrait
            } else {
                Part::Menu
            }
        }
        "stage" => Part::Stage,
        "param" | "common" => Part::Params,
        "item" | "assist" | "pokemon" | "boss" | "enemy" => Part::Item,
        _ => Part::Other,
    }
}

fn read_info(folder: &Path) -> Info {
    let mut out = Info::default();
    let Ok(raw) = std::fs::read(folder.join("info.toml")) else { return out };
    let text = String::from_utf8_lossy(&raw).to_string();
    let Ok(t) = text.trim_start_matches('\u{feff}').parse::<toml::Table>() else { return out };
    let g = |k: &str| match t.get(k) {
        Some(toml::Value::String(s)) => s.trim().to_string(),
        Some(toml::Value::Array(a)) => a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", "),
        Some(v) if !v.is_table() => v.to_string(),
        _ => String::new(),
    };
    out.display_name = g("display_name");
    out.authors = g("authors");
    out.version = g("version");
    out.description = g("description");
    out.category = g("category");
    out
}

pub fn scan(folder: &Path) -> Result<Scan> {
    use std::hash::{Hash, Hasher};
    let mut s = Scan { folder: folder.to_path_buf(), info: read_info(folder), ..Default::default() };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let walk = walkdir::WalkDir::new(folder).sort_by_file_name().into_iter()
        .filter_entry(|e| e.depth() == 0 || !(e.file_type().is_dir() && e.file_name().to_string_lossy().starts_with('.')));
    for e in walk {
        let e = e?;
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e.path().strip_prefix(folder)?.to_string_lossy().replace('\\', "/");
        let md = e.metadata()?;
        rel.hash(&mut h);
        md.len().hash(&mut h);
        md.modified().ok().hash(&mut h);
        s.size += md.len();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') {
            continue;
        }
        if matches!(ext(&name), "webp" | "png" | "jpg" | "jpeg" | "gif") && !rel.contains('/') {
            s.previews.push(e.path().to_path_buf());
            continue;
        }
        if SKIP.contains(&name.as_str()) {
            continue;
        }
        let path = arc_path(&rel).to_lowercase();
        if name.ends_with(".nro") && !path.starts_with("prebuilt:") {
            s.plugins.push(rel);
            continue;
        }
        if !path.contains('/') || path.starts_with("flags/") {
            s.loose.push(rel);
            continue;
        }
        let (target, region, is_patch) = target_of(&path);
        let own = slots::owner(&path);
        s.files.push(ModFile {
            part: part_of(&path),
            fighter: own.as_ref().map(|o| o.0.clone()),
            slot: own.and_then(|o| o.1),
            size: md.len(),
            full: e.path().to_path_buf(),
            rel,
            path,
            target,
            region,
            is_patch,
        });
    }
    let cfg = folder.join("config.json");
    if cfg.is_file() {
        let raw = std::fs::read(&cfg)?;
        let raw = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw);
        s.config = Some(serde_json::from_slice(raw).map_err(|e| e.to_string()).map(hyphens));
    }
    s.previews.sort_by_key(|p| !p.file_name().unwrap().to_string_lossy().to_lowercase().starts_with("preview"));
    s.stamp = h.finish();
    s.adds = s.plugins.iter().any(|p| std::fs::read(s.folder.join(p)).map_or(false, |d| memfind(&d, b"add_chara_db_entry_info")));
    if s.adds { s.added = find_added(&s); }
    Ok(s)
}

fn find_added(s: &Scan) -> Option<Added> {
    // (its portraits are the ones with a name the game hasn't)
    let mut pics: BTreeMap<&str, usize> = BTreeMap::new();
    for f in s.files.iter().filter(|f| f.part == Part::Portrait) {
        if let Some(id) = f.fighter.as_deref().filter(|id| roster::find(id).is_none()) { *pics.entry(id).or_default() += 1; }
    }
    let id = pics.into_iter().max_by_key(|x| x.1)?.0;
    let uses = s.fighters();
    let (base, slots) = uses.iter().filter(|u| roster::find(&u.id).is_some())
        .map(|u| (u.id.clone(), u.skin_slots.iter().copied().filter(|c| *c > 7).collect::<Vec<_>>()))
        .chain(uses.iter().filter(|u| u.id == id).map(|u| (u.id.clone(), u.skin_slots.clone())))
        .filter(|x| !x.1.is_empty()).max_by_key(|x| x.1.len())?;
    let text = s.files.iter().filter(|f| f.is_patch && f.target == "ui/message/msg_name.msbt")
        .min_by_key(|f| match f.region.as_deref() { None => 0, Some("us_en") => 1, Some("eu_en") => 2, _ => 3 })
        .and_then(|f| std::fs::read(&f.full).ok()).map(|d| crate::check::decode_text(&d));
    let name = text.and_then(|t| name_in(&t, id)).or_else(|| Some(s.info.display_name.clone()).filter(|n| !n.is_empty())).unwrap_or_else(|| title(id));
    Some(Added { id: id.into(), name, base, slots })
}

/// A fighter's name in an .xmsbt: the entry the select screen shows, or the plain one.
fn name_in(text: &str, id: &str) -> Option<String> {
    ["nam_chr1", "nam_chr0"].iter().find_map(|k| {
        let rx = Regex::new(&format!(r#"(?is)<entry[^>]*label\s*=\s*"{k}_\d+_{}"[^>]*>\s*<text>([^<]*)</text>"#, regex::escape(id))).unwrap();
        let t = rx.captures(text)?[1].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        (!t.is_empty()).then_some(t)
    })
}

/// ARCropolis reads new_dir_files and new-dir-files alike: the second everywhere here.
fn hyphens(v: serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(o) => serde_json::Value::Object(o.into_iter().map(|(k, v)| (k.replace('_', "-"), v)).collect()),
        v => v,
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FighterUse {
    pub id: String,
    pub name: String,
    pub slots: Vec<u16>,
    /// The slots whose model it replaces (a skin), as against ones it only gives sounds or portraits.
    pub skin_slots: Vec<u16>,
    pub any_slot: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PartUse {
    pub id: String,
    pub label: String,
    pub files: usize,
    pub size: u64,
    pub slots: Vec<u16>,
}

impl Scan {
    pub fn fighters(&self) -> Vec<FighterUse> {
        let mut m: BTreeMap<&str, (BTreeSet<u16>, BTreeSet<u16>, bool)> = BTreeMap::new();
        for f in &self.files {
            let Some(who) = &f.fighter else { continue };
            let e = m.entry(who).or_default();
            match &f.slot {
                Some(s) => {
                    e.0.insert(s.slot);
                    if f.part == Part::Model && matches!(ext(&f.path), "numdlb" | "numshb" | "nutexb" | "numatb" | "nusktb") {
                        e.1.insert(s.slot);
                    }
                }
                None => e.2 = true,
            }
        }
        let mut out: Vec<FighterUse> = m.into_iter().map(|(id, (slots, skins, any))| FighterUse {
            name: roster::find(id).map(|f| f.name.to_string()).unwrap_or_else(|| title(id)),
            id: id.to_string(),
            slots: slots.into_iter().collect(),
            skin_slots: skins.into_iter().collect(),
            any_slot: any,
        }).collect();
        out.sort_by_key(|f| std::cmp::Reverse(f.skin_slots.len() * 100 + f.slots.len()));
        out
    }

    pub fn parts(&self) -> Vec<PartUse> {
        let mut m: BTreeMap<Part, (usize, u64, BTreeSet<u16>)> = BTreeMap::new();
        for f in &self.files {
            let e = m.entry(f.part).or_default();
            e.0 += 1;
            e.1 += f.size;
            if let Some(s) = &f.slot {
                e.2.insert(s.slot);
            }
        }
        if !self.plugins.is_empty() {
            m.entry(Part::Code).or_default().0 += self.plugins.len();
        }
        m.into_iter().map(|(p, (files, size, slots))| PartUse { id: p.id(), label: p.label().into(), files, size, slots: slots.into_iter().collect() }).collect()
    }

    /// New costume folders the mod's config.json asks for.
    pub fn new_dirs(&self) -> Vec<String> {
        let Some(Ok(c)) = &self.config else { return vec![] };
        let mut out: Vec<String> = c["new-dir-infos"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(|s| s.trim_matches('/').to_lowercase())).collect();
        out.extend(c["new-dir-infos-base"].as_object().into_iter().flatten().map(|(k, _)| k.trim_matches('/').to_lowercase()));
        out.sort();
        out.dedup();
        out
    }

    /// One line saying what the mod is.
    pub fn summary(&self) -> String {
        let fs = self.fighters();
        let has = |p: Part| self.files.iter().any(|f| f.part == p);
        let who = |f: &FighterUse| if f.slots.is_empty() { f.name.clone() } else { format!("{} {}", f.name, roster::slots_text(&f.slots)) };
        if !self.plugins.is_empty() {
            if self.adds {
                return fs.first().map_or("New fighter".into(), |f| format!("New fighter, built on {}", who(f)));
            }
            return match fs.first() {
                Some(f) => format!("Moveset for {}", who(f)),
                None if self.files.is_empty() => "Code plugin".into(),
                None => "Code plugin with its own files".into(),
            };
        }
        if let Some(f) = fs.iter().find(|f| !f.skin_slots.is_empty()) {
            let more = fs.iter().filter(|g| !g.skin_slots.is_empty()).count() - 1;
            let base = format!("Skin for {} {}", f.name, roster::slots_text(&f.skin_slots));
            return if more > 0 { format!("{base} and {more} more fighter{}", if more == 1 { "" } else { "s" }) } else { base };
        }
        if let Some(f) = fs.first() {
            let what = if has(Part::Voice) { "Voice" } else if has(Part::Sfx) { "Sound effects" } else if has(Part::Motion) { "Animations" }
                else if has(Part::Effect) { "Effects" } else if has(Part::Victory) { "Victory screen" } else if has(Part::Portrait) { "Portraits" }
                else if has(Part::Params) { "Gameplay change" } else { "Files" };
            let more = fs.len() - 1;
            let base = format!("{what} for {}", who(f));
            return if more > 0 { format!("{base} and {more} more fighter{}", if more == 1 { "" } else { "s" }) } else { base };
        }
        if has(Part::Stage) {
            let mut st: Vec<String> = self.files.iter().filter(|f| f.part == Part::Stage).filter_map(|f| f.path.split('/').nth(1).map(String::from)).collect();
            st.sort();
            st.dedup();
            return if st.len() == 1 { format!("Stage: {}", st[0]) } else { format!("{} stages", st.len()) };
        }
        let songs = self.files.iter().filter(|f| f.part == Part::Music).count();
        if songs > 0 {
            return format!("Music, {songs} track{}", if songs == 1 { "" } else { "s" });
        }
        for (p, t) in [(Part::Victory, "Victory themes"), (Part::Movie, "Movies"), (Part::Item, "Items"), (Part::Effect, "Effects"), (Part::Voice, "Announcer"),
            (Part::Sfx, "Sounds"), (Part::Params, "Gameplay change"), (Part::Menu, "Menu look"), (Part::Names, "Names and text"), (Part::Portrait, "Portraits")] {
            if has(p) {
                return t.into();
            }
        }
        if self.files.is_empty() { "No game files".into() } else { "Game files".into() }
    }
}

pub fn memfind(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

pub fn title(s: &str) -> String {
    s.split(['_', ' ']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

/// The folders under `top` laid out as the game is, each a mod of its own (mods.py find_roots).
pub fn find_roots(top: &Path) -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if depth > 12 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut dirs: Vec<PathBuf> = rd.flatten().filter(|e| e.file_type().map_or(false, |t| t.is_dir())).map(|e| e.path()).collect();
        dirs.sort();
        let is_root = |p: &Path| {
            let n = p.file_name().unwrap().to_string_lossy().to_lowercase();
            TOP.contains(&n.as_str()) || n == "flags"
        };
        if dirs.iter().any(|p| is_root(p)) {
            out.push(d.to_path_buf());
        }
        for p in dirs.iter().filter(|p| !is_root(p) && p.file_name().unwrap() != "__MACOSX") {
            walk(p, out, depth + 1);
        }
    }
    let mut out = vec![];
    walk(top, &mut out, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_added_fighters_name() {
        let t = "<xmsbt><entry label=\"nam_chr0_00_shadow\"><text>Shadow 0</text></entry>\n<entry label=\"nam_chr1_00_shadow\">\n<text>Shadow &amp;\nCo</text></entry></xmsbt>";
        assert_eq!(name_in(t, "shadow").as_deref(), Some("Shadow & Co"));
        assert_eq!(name_in(t, "shado"), None);
    }

    #[test]
    fn an_added_fighters_portraits() {
        let a = Added { id: "shadow".into(), name: "Shadow".into(), base: "sonic".into(), slots: (66..74).collect() };
        assert_eq!((a.portrait(66), a.portrait(73), a.portrait(3)), (0, 7, 3));
        assert!(a.has("sonic", 70) && !a.has("sonic", 1) && !a.has("luigi", 70));
    }
}
