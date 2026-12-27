//! Does a mod work? Everything that can be told from its files, without starting the game.
use crate::{arcidx::ArcIndex, roster, scan::{ModFile, Part, Scan}, slots, tex};
use once_cell::sync::Lazy;
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// It won't load, or it can crash or hang the game.
    Broken,
    /// It loads, and something will look or sound wrong.
    Warn,
    Note,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub level: Level,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub files: Vec<String>,
    /// What the app can do about it: "drop-files", "hide-yml", "fix-config", "fix-info", "pick-slot", "raise-slots"
    #[serde(default)]
    pub fix: Option<String>,
}

fn f(id: &str, level: Level, title: impl Into<String>, detail: impl Into<String>, files: Vec<String>) -> Finding {
    Finding { id: id.into(), level, title: title.into(), detail: detail.into(), files, fix: None }
}

fn fixable(mut x: Finding, fix: &str) -> Finding {
    x.fix = Some(fix.into());
    x
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

fn ext(p: &str) -> &str {
    p.rsplit('/').next().and_then(|n| n.rsplit_once('.')).map(|x| x.1).unwrap_or("")
}

/// Text in whatever encoding the file really is (patches often say UTF-16 and are UTF-8).
pub fn decode_text(d: &[u8]) -> String {
    let wide = |d: &[u8], le: bool| {
        let u: Vec<u16> = d.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&u)
    };
    match d {
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).to_string(),
        [0xFF, 0xFE, r @ ..] => wide(r, true),
        [0xFE, 0xFF, r @ ..] => wide(r, false),
        [_, 0, _, 0, ..] => wide(d, true),
        [0, _, 0, _, ..] => wide(d, false),
        _ => String::from_utf8_lossy(d).to_string(),
    }
}

fn xml(d: &[u8], root: &str) -> Result<(), String> {
    let text = decode_text(d);
    let body = text.trim_start_matches('\u{feff}').trim_start();
    // (the declaration's encoding is often wrong; the parser is given text already decoded)
    let body = if body.starts_with("<?xml") { body.find("?>").map(|i| &body[i + 2..]).unwrap_or(body) } else { body };
    match roxmltree::Document::parse(body.trim_start()) {
        Err(e) => Err(format!("its text has a mistake at line {}, so none of it applies", e.pos().row)),
        Ok(doc) if doc.root_element().tag_name().name() != root => Err(format!("it holds <{}>, not <{root}>", doc.root_element().tag_name().name())),
        Ok(doc) if doc.root_element().first_element_child().is_none() => Err("it is empty".into()),
        Ok(_) => Ok(()),
    }
}

fn ssbh(d: &[u8], magic: &[u8; 4]) -> Result<(), String> {
    if d.get(..4) != Some(b"HBSS") {
        return Err("it isn't a Smash model file".into());
    }
    if d.get(0x10..0x14) != Some(magic) {
        return Err("it's a different kind of model file under this name".into());
    }
    Ok(())
}

fn guarded<T>(what: &str, r: impl FnOnce() -> Result<T, Box<dyn std::error::Error>> + std::panic::UnwindSafe) -> Result<T, String> {
    match std::panic::catch_unwind(r) {
        Ok(Ok(v)) => Ok(v),
        _ => Err(format!("its {what} data is damaged or cut short")),
    }
}

fn nus3audio(d: &[u8]) -> Result<(), String> {
    let u = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    if d.get(..4) != Some(b"NUS3") || d.get(8..12) != Some(b"AUDI") {
        return Err(match d.get(..4) {
            Some(b"RIFF") => "it's a .wav with its name changed; the game needs a real .nus3audio".into(),
            Some(b"IDSP") | Some(b"OPUS") => "it's a bare sound file with its name changed; the game needs a real .nus3audio".into(),
            _ => "it isn't a .nus3audio sound".into(),
        });
    }
    if u(4).unwrap_or(0) + 8 > d.len() {
        return Err(format!("it was cut short: {} of {} bytes", d.len(), u(4).unwrap_or(0) + 8));
    }
    let mut o = 12;
    while o + 8 <= d.len() {
        let (tag, size) = (&d[o..o + 4], u(o + 4).unwrap_or(0));
        if tag == b"ADOF" {
            for i in 0..size / 8 {
                let (at, len) = (u(o + 8 + i * 8).unwrap_or(usize::MAX), u(o + 12 + i * 8).unwrap_or(0));
                if at.saturating_add(len) > d.len() {
                    return Err(format!("sound {} runs past the end of the file", i + 1));
                }
                if len >= 4 && matches!(&d[at..at + 4], b"RIFF" | b"ID3\x03" | b"OggS" | b"fLaC") {
                    return Err(format!("sound {} inside it is a format the game can't play", i + 1));
                }
            }
        }
        if tag == b"PACK" {
            break;
        }
        o += 8 + size;
    }
    Ok(())
}

fn prc(d: &[u8]) -> Result<(), String> {
    if d.get(..8) != Some(b"paracobn") {
        return Err("it isn't a game settings (.prc) file".into());
    }
    let u = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).unwrap_or(usize::MAX);
    let at = 0x10usize.saturating_add(u(8)).saturating_add(u(12));
    match d.get(at) {
        Some(12) => Ok(()),
        _ => Err("its data is damaged or cut short".into()),
    }
}

/// The matching problem in one file's bytes, or None.
pub fn file_problem(path: &str, d: &[u8]) -> Option<String> {
    let e = ext(path);
    if d.is_empty() {
        const REAL: &[&str] = &["nutexb", "bntx", "numshb", "numdlb", "numatb", "nusktb", "nuanmb", "nuhlpb", "nusrcmdlb", "xmb", "prc", "stdat", "stprm", "prcx",
            "prcxml", "msbt", "xmsbt", "nus3audio", "nus3bank", "eff", "lvd", "nro", "webm", "arc", "sqb"];
        // (plugins leave empty marker files of their own about)
        return REAL.contains(&e).then(|| "it's an empty file".into());
    }
    let head = String::from_utf8_lossy(&d[..d.len().min(64)]).trim_start().to_lowercase();
    if head.starts_with("<!doctype html") || head.starts_with("<html") {
        return Some("it's a web page: the download that made it had failed".into());
    }
    if d.starts_with(b"PK\x03\x04") || d.starts_with(b"7z\xBC\xAF") || d.starts_with(b"Rar!") {
        return Some("it's still packed in an archive".into());
    }
    if !matches!(e, "tonelabel" | "bin" | "numshexb") && d.iter().take(1 << 16).all(|b| *b == 0) && d.iter().all(|b| *b == 0) {
        return Some("it holds nothing but zeros".into());
    }
    let magic = |at: usize, m: &[u8], what: &str| if d.get(at..at + m.len()) == Some(m) { None } else { Some(format!("it isn't {what}")) };
    let owned = d.to_vec();
    match e {
        "nutexb" => tex::nutexb(d).err().map(|e| e.to_string()),
        "bntx" => tex::bntx(d).err().map(|e| e.to_string()),
        "numshb" => ssbh(d, b"HSEM").and_then(|_| guarded("mesh", move || Ok(ssbh_data::mesh_data::MeshData::read(&mut std::io::Cursor::new(owned)).map(|_| ())?))).err(),
        "numdlb" => ssbh(d, b"LDOM").and_then(|_| guarded("model", move || Ok(ssbh_data::modl_data::ModlData::read(&mut std::io::Cursor::new(owned)).map(|_| ())?))).err(),
        "nusrcmdlb" => ssbh(d, b"LDOM").err(),
        "numatb" => ssbh(d, b"LTAM").and_then(|_| guarded("material", move || Ok(ssbh_data::matl_data::MatlData::read(&mut std::io::Cursor::new(owned)).map(|_| ())?))).err(),
        "nusktb" => ssbh(d, b"LEKS").and_then(|_| guarded("skeleton", move || Ok(ssbh_data::skel_data::SkelData::read(&mut std::io::Cursor::new(owned)).map(|_| ())?))).err(),
        "nuanmb" => ssbh(d, b"MINA").err(),
        "nuhlpb" => ssbh(d, b"BPLH").err(),
        "nus3audio" | "patch3audio" => nus3audio(d).err(),
        "nus3bank" => magic(0, b"NUS3", "a sound bank"),
        "prc" | "stdat" | "stprm" | "prcx" | "stdatx" | "stprmx" => prc(d).err(),
        "prcxml" | "stdatxml" | "stprmxml" => xml(d, "struct").err(),
        "xmsbt" => xml(d, "xmsbt").err(),
        "msbt" => magic(0, b"MsgStdBn", "a game text file"),
        "xmb" => magic(0, b"XMB ", "an .xmb file"),
        "eff" => magic(0, b"EFFN", "an effects file"),
        "arc" => magic(0, b"SARC", "a menu layout"),
        "sqb" => magic(0, b"SQB\0", "a sound sequence"),
        "webm" => magic(0, b"\x1A\x45\xDF\xA3", "a .webm movie"),
        "lvd" => magic(6, b"LVD1", "a stage collision file"),
        "nro" => magic(0x10, b"NRO0", "a Switch code plugin"),
        _ => None,
    }
}

static MODEL_FILES: &[&str] = &["model.numdlb", "model.numshb", "model.numatb", "model.nusktb"];

/// Paths by hash: some configs name a file only by its hash.
#[derive(Default)]
pub struct Shared(HashSet<u64>);
impl Shared {
    pub fn contains(&self, path: &str) -> bool {
        self.0.contains(&crate::hash::hash40(path))
    }
    fn add(&mut self, v: &Value) {
        let of = |t: &str| t.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_else(|| crate::hash::hash40(t));
        if let Some(t) = v.as_str() {
            self.0.insert(of(t));
        } else if let (Some(n), Some(p)) = (v["file-name"].as_str().or(v["file_name"].as_str()), v["parent"].as_str()) {
            self.0.insert(crate::hash::join(crate::hash::hash40(&format!("{}/", p.trim_end_matches('/'))), of(n)));
        }
    }
}

/// The paths a mod's config.json promises: (directory files, share targets)
pub fn config_files(c: &Value) -> (Vec<String>, Shared) {
    let mut listed = vec![];
    for (_dir, files) in c["new-dir-files"].as_object().into_iter().flatten() {
        listed.extend(files.as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(|s| s.to_lowercase()));
    }
    let mut shared = Shared::default();
    for k in ["share-to-vanilla", "share-to-added", "new-shared-files"] {
        for (_src, to) in c[k].as_object().into_iter().flatten() {
            match to {
                Value::Array(a) => a.iter().for_each(|v| shared.add(v)),
                v => shared.add(v),
            }
        }
    }
    (listed, shared)
}

/// What a mod changes, for playing online.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Online {
    /// "safe" | "match" (everyone in the room needs it) | "unsafe"
    pub level: String,
    pub reasons: Vec<String>,
}

pub fn online(s: &Scan) -> Online {
    static RX: Lazy<Vec<(Regex, bool, &str)>> = Lazy::new(|| {
        let r = |x: &str| Regex::new(x).unwrap();
        vec![
            (r(r"^fighter/[^/]+/param/|^fighter/common/param/|^param/|^common/param/"), true, "changes damage, speed or other fight numbers"),
            (r(r"^fighter/[^/]+/motion/.+/motion_list\.|motdiff$"), true, "changes move timings"),
            (r(r"^stage/[^/]+/.+(\.lvd|/param/.+\.(prc|stprm|stdat))$"), true, "changes a stage's floor or rules"),
            (r(r"^(item|assist|pokemon)/.+\.prc$|^item/[^/]+/param/"), true, "changes how items behave"),
            (r(r"^fighter/[^/]+/motion/[^/]+/c\d{2,3}/j0\d[^/]*\.nuanmb$|^camera/fighter/|^stage/resultstage"), false, "changes the results screen"),
            (r(r"^stage/"), false, "changes a stage"),
            (r(r"movie/"), false, "changes a movie"),
            (r(r"^stream:/sound/bgm/bgm_z"), false, "changes a victory theme"),
        ]
    });
    static FACE: Lazy<Regex> = Lazy::new(|| Regex::new(r"/(a00default|a00eyelid|a00face|entry|j0\d|.*(eye|mouth|face|blink).*)[^/]*\.nuanmb$").unwrap());
    static BODY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^fighter/[^/]+/motion/body/c\d{2,3}/.+\.nuanmb$").unwrap());
    let (mut hard, mut soft) = (BTreeSet::new(), BTreeSet::new());
    if !s.plugins.is_empty() {
        hard.insert("runs its own code".to_string());
    }
    for x in &s.files {
        if x.is_patch && matches!(x.target.rsplit('.').next(), Some("prc" | "stdat" | "stprm")) && !x.path.starts_with("ui/") {
            hard.insert("changes game numbers".into());
        }
        for (rx, bad, why) in RX.iter() {
            if rx.is_match(&x.path) {
                if *bad { hard.insert(why.to_string()); } else { soft.insert(why.to_string()); }
                break;
            }
        }
        if BODY.is_match(&x.path) && !FACE.is_match(&x.path) {
            hard.insert("changes fighting animations (hitboxes follow them)".into());
        }
        if x.slot.as_ref().map_or(false, |r| r.slot > 7) {
            hard.insert("adds costume slots other players don't have".into());
        }
    }
    let level = if !hard.is_empty() { "unsafe" } else if !soft.is_empty() { "match" } else { "safe" };
    Online { level: level.into(), reasons: hard.into_iter().chain(soft).collect() }
}

fn show(v: &BTreeSet<String>) -> String {
    let a: Vec<&String> = v.iter().take(3).collect();
    let mut t = a.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
    if v.len() > 3 {
        t += &format!(" and {} more", v.len() - 3);
    }
    t
}

fn leaf(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// Every check that needs only this mod. `arc`: the game's file list, when it has been read.
pub fn check(s: &Scan, arc: Option<&ArcIndex>) -> Vec<Finding> {
    let mut out: Vec<Finding> = vec![];
    if s.files.is_empty() && s.plugins.is_empty() {
        let inner = crate::scan::find_roots(&s.folder);
        out.push(if inner.iter().any(|r| r != &s.folder) {
            fixable(f("nested", Level::Broken, "Its files are one folder too deep", "The game looks for folders such as fighter and ui at the top of a mod, and here they are inside another folder. Nothing in it loads.", vec![]), "unnest")
        } else {
            f("empty", Level::Broken, "There's nothing in it the game can load", "It has no game files (fighter, ui, sound, stage and so on) and no code plugin.", vec![])
        });
        return out;
    }

    // ---- each file by itself
    let bad: Vec<(String, String)> = s.files.par_iter().filter_map(|x| {
        let d = match std::fs::read(&x.full) {
            Ok(d) => d,
            Err(e) => return Some((x.rel.clone(), format!("it can't be opened ({e})"))),
        };
        file_problem(&x.path, &d).map(|p| (x.rel.clone(), p))
    }).collect();
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (rel, why) in bad {
        by.entry(why).or_default().push(rel);
    }
    for (why, files) in by {
        let model = files.iter().any(|p| matches!(ext(p), "numshb" | "numdlb" | "numatb" | "nusktb" | "nuanmb" | "prc" | "eff"));
        let names: BTreeSet<String> = files.iter().map(|p| leaf(p).to_string()).collect();
        // (seen in test launches: the game gets through a match with a model texture cut short, and not with a cut mesh)
        let skin = files.iter().all(|p| ext(p) == "nutexb");
        let cant = if model { "The game crashes when it loads a file like this." } else if skin { "The game still runs, but that part of the model will look wrong." } else { "That part will be missing, wrong, or crash the game." };
        let t = if files.len() == 1 { format!("{} is damaged", leaf(&files[0])) } else { format!("{} files are damaged", files.len()) };
        let d = if files.len() == 1 { format!("{}. {cant}", cap(&why)) } else { format!("{}: {why}. {cant}", show(&names)) };
        out.push(fixable(f("damaged", if skin { Level::Warn } else { Level::Broken }, t, d, files), "reinstall"));
    }
    for p in &s.plugins {
        if let Ok(d) = std::fs::read(s.folder.join(p)) {
            if let Some(why) = file_problem(p, &d) {
                out.push(fixable(f("damaged", Level::Broken, format!("{} is damaged", leaf(p)), format!("{}. Its code can't run.", cap(&why)), vec![p.clone()]), "reinstall"));
            } else {
                plugin(p, &d, &mut out);
            }
        }
    }

    config(s, arc, &mut out);
    models(s, arc, &mut out);
    if s.plugins.is_empty() {
        portraits(s, &mut out);
    }
    paths(s, arc, &mut out);

    // ---- sources ARCropolis reads in its own way
    static YML_FLAGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^\s*flags:\s*$").unwrap());
    for x in s.files.iter().filter(|x| leaf(&x.path) == "motion_list.yml") {
        let t = std::fs::read_to_string(&x.full).unwrap_or_default();
        let n = YML_FLAGS.find_iter(&t).count();
        if n > 0 && ["unk_800", "unk_1000", "unk_2000"].iter().any(|k| t.matches(k).count() < n) {
            let whole = s.files.iter().any(|y| y.path == x.path.replace(".yml", ".bin"));
            out.push(if whole {
                f("old-motion", Level::Note, "Has an old-style move list next to a good one", "OpenSmash uses the good one, so this is only untidy.", vec![x.rel.clone()])
            } else {
                f("old-motion", Level::Broken, "Its move list is in a format the game no longer reads", "Matches with this costume crash. The mod needs an update from its author.", vec![x.rel.clone()])
            });
        }
    }

    // ---- info.toml, preview
    if let Ok(raw) = std::fs::read(s.folder.join("info.toml")) {
        let t = String::from_utf8_lossy(&raw).to_string();
        let bad = match t.trim_start_matches('\u{feff}').parse::<toml::Table>() {
            Err(_) => true,
            Ok(t) => ["display_name", "authors", "version", "description", "category"].iter().any(|k| t.get(*k).map_or(false, |v| !v.is_str())),
        };
        if bad {
            out.push(fixable(f("info", Level::Note, "Its info file has a mistake in it", "The in-game mod list shows the folder's name instead of the mod's. The mod itself is fine.", vec!["info.toml".into()]), "fix-info"));
        }
    }
    out.sort_by_key(|x| x.level);
    out
}

pub fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn plugin(p: &str, d: &[u8], out: &mut Vec<Finding>) {
    use crate::scan::memfind;
    let size = d.get(0x18..0x1C).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).unwrap_or(0);
    if size > d.len() {
        out.push(fixable(f("damaged", Level::Broken, format!("{} was cut short", leaf(p)), "Its code can't run.", vec![p.into()]), "reinstall"));
        return;
    }
    if memfind(d, b"libsmashline_hook") || memfind(d, b"add_acmd_load_hook") || memfind(d, b"replace_acmd_script") {
        out.push(f("old-plugin", Level::Broken, "Its code was built for an old plugin system", "It needs Smashline 1, which OpenSmash doesn't have. The game stops when it starts with this mod on.", vec![p.into()]));
    }
    for (mark, name) in [(&b"hunter_ssbu"[..], "Hunter"), (b"cupheadplugin", "Cuphead"), (b"ssbexo", "SSB Exo")] {
        if memfind(d, mark) {
            out.push(f("known-bad", Level::Warn, format!("Players report {name} crashing on OpenSmash"), "Its current version was built for an older game update. Run a test boot before you rely on it.", vec![p.into()]));
        }
    }
}

fn config(s: &Scan, arc: Option<&ArcIndex>, out: &mut Vec<Finding>) {
    let c = match &s.config {
        None => return,
        Some(Err(e)) => {
            out.push(f("config", Level::Broken, "Its config.json can't be read", format!("New costume slots and added files won't load, and OpenSmash can refuse to apply your mods at all. The mistake: {e}."), vec!["config.json".into()]));
            return;
        }
        Some(Ok(c)) => c,
    };
    let have: HashSet<&str> = s.files.iter().map(|x| x.target.as_str()).collect();
    let (listed, shared) = config_files(c);
    let in_game = |p: &str| arc.map_or(true, |a| a.has(p));
    let missing: BTreeSet<String> = listed.iter().filter(|p| !p.starts_with("0x") && !have.contains(p.as_str()) && !shared.contains(p) && !in_game(p)).cloned().collect();
    if !missing.is_empty() && arc.is_some() {
        let core: Vec<&String> = missing.iter().filter(|p| matches!(ext(p), "numdlb" | "numshb" | "numatb" | "nusktb")).collect();
        let files: Vec<String> = missing.iter().cloned().collect();
        out.push(fixable(if !core.is_empty() {
            f("promised", Level::Broken, format!("It promises {} it doesn't have", plural(files.len(), "file", "files")),
                "Its config.json tells the game to load models that aren't in the mod. The game crashes when it reaches for one.", files)
        } else {
            f("promised", Level::Note, format!("Its config lists {} it doesn't have", plural(files.len(), "file", "files")), "The game skips these. Nothing to see in a match.", files)
        }, "fix-config"));
    }
    // added slots the files are for and the config isn't, after someone renamed folders by hand
    let mut disk: BTreeMap<String, BTreeSet<u16>> = BTreeMap::new();
    for x in s.files.iter().filter(|x| x.path.starts_with("fighter/")) {
        if let Some(r) = &x.slot {
            if r.slot > 7 {
                disk.entry(r.fighter.clone()).or_default().insert(r.slot);
            }
        }
    }
    let mut conf: BTreeMap<String, BTreeSet<u16>> = BTreeMap::new();
    for d in s.new_dirs() {
        if let Some((_, Some(r))) = slots::owner(&d) {
            if r.slot > 7 {
                conf.entry(r.fighter).or_default().insert(r.slot);
            }
        }
    }
    for (who, want) in &conf {
        let got = disk.get(who).cloned().unwrap_or_default();
        if !got.is_empty() && got.is_disjoint(want) {
            let name = roster::find(who).map(|x| x.name).unwrap_or(who);
            out.push(f("stale-config", Level::Broken, "Its costume slot was changed by hand, halfway",
                format!("Its files are for {name} {}, but its config.json still sets up {}. Those costumes crash or don't show.",
                    roster::slots_text(&got.iter().copied().collect::<Vec<_>>()), roster::slots_text(&want.iter().copied().collect::<Vec<_>>())), vec!["config.json".into()]));
        }
    }
}

struct Folder<'a> {
    files: HashMap<String, &'a ModFile>,
}

fn models(s: &Scan, arc: Option<&ArcIndex>, out: &mut Vec<Finding>) {
    let mut dirs: BTreeMap<String, Folder> = BTreeMap::new();
    for x in &s.files {
        if x.part == Part::Model && !x.is_patch {
            if let Some((d, n)) = x.path.rsplit_once('/') {
                dirs.entry(d.to_string()).or_insert(Folder { files: HashMap::new() }).files.insert(n.to_string(), x);
            }
        }
    }
    let shared = match &s.config { Some(Ok(c)) => config_files(c).1, _ => Shared::default() };
    let mut lost_mesh: Vec<(String, BTreeSet<String>)> = vec![];
    let mut lost_mat: Vec<(String, BTreeSet<String>)> = vec![];
    let mut lost_tex: Vec<(String, BTreeSet<String>)> = vec![];
    let mut halves = vec![];
    let mut cores: Vec<(String, BTreeSet<String>)> = vec![];
    let rows: Vec<_> = dirs.par_iter().map(|(dir, fo)| {
        let read = |n: &str| fo.files.get(n).and_then(|x| std::fs::read(&x.full).ok());
        let cur = |d: Vec<u8>| std::io::Cursor::new(d);
        let modl = read("model.numdlb").and_then(|d| guarded("", move || Ok(ssbh_data::modl_data::ModlData::read(&mut cur(d))?)).ok());
        let mesh = read("model.numshb").and_then(|d| guarded("", move || Ok(ssbh_data::mesh_data::MeshData::read(&mut cur(d))?)).ok());
        let matl = read("model.numatb").and_then(|d| guarded("", move || Ok(ssbh_data::matl_data::MatlData::read(&mut cur(d))?)).ok());
        let mut a = BTreeSet::new();
        let mut b = BTreeSet::new();
        let mut t = BTreeSet::new();
        if let (Some(m), Some(g)) = (&modl, &mesh) {
            let names: HashSet<(String, u64)> = g.objects.iter().map(|o| (o.name.clone(), o.subindex)).collect();
            a.extend(m.entries.iter().filter(|e| !names.contains(&(e.mesh_object_name.clone(), e.mesh_object_subindex))).map(|e| e.mesh_object_name.clone()));
        }
        if let (Some(m), Some(l)) = (&modl, &matl) {
            let names: HashSet<&str> = l.entries.iter().map(|e| e.material_label.as_str()).collect();
            b.extend(m.entries.iter().filter(|e| !names.contains(e.material_label.as_str())).map(|e| e.material_label.clone()));
        }
        if let Some(l) = &matl {
            // (only the materials a mesh uses: leftovers in a material file point at all sorts of things)
            let used: Option<HashSet<&str>> = modl.as_ref().map(|m| m.entries.iter().map(|e| e.material_label.as_str()).collect());
            for e in l.entries.iter().filter(|e| used.as_ref().map_or(true, |u| u.contains(e.material_label.as_str()))) {
                for x in &e.textures {
                    let n = x.data.to_lowercase();
                    if n.is_empty() || n.starts_with('/') || n.starts_with('#') || n.contains("default_") {
                        continue;
                    }
                    let file = format!("{n}.nutexb");
                    let p = format!("{dir}/{file}");
                    if !fo.files.contains_key(&file) && !shared.contains(&p) && arc.map_or(true, |a| !a.has(&p)) && arc.is_some() {
                        t.insert(file);
                    }
                }
            }
        }
        (dir.clone(), a, b, t, fo.files.contains_key("model.numshb"), fo.files.contains_key("model.numdlb"), modl.is_some() || mesh.is_some())
    }).collect();
    for (dir, a, b, t, has_mesh, has_modl, _) in rows {
        let slot = slots::owner(&format!("{dir}/x")).and_then(|o| o.1).map(|r| r.slot).unwrap_or(0);
        if !a.is_empty() { lost_mesh.push((dir.clone(), a)); }
        if !b.is_empty() { lost_mat.push((dir.clone(), b)); }
        if !t.is_empty() { lost_tex.push((dir.clone(), t)); }
        let there = |n: &str| dirs[&dir].files.contains_key(n) || shared.contains(&format!("{dir}/{n}")) || arc.map_or(true, |x| x.has(&format!("{dir}/{n}")));
        if slot > 7 && arc.is_some() {
            let gone: BTreeSet<String> = MODEL_FILES.iter().filter(|n| !there(n)).map(|n| n.to_string()).collect();
            if !gone.is_empty() && dir.contains("/model/body/") {
                cores.push((dir.clone(), gone));
            }
        } else if has_mesh != has_modl && arc.map_or(false, |x| x.has(&format!("{dir}/model.numshb"))) {
            halves.push(dir.clone());
        }
    }
    let every = |v: &[(String, BTreeSet<String>)]| -> (BTreeSet<String>, Vec<String>) { (v.iter().flat_map(|x| x.1.clone()).collect(), v.iter().map(|x| x.0.clone()).collect()) };
    if !cores.is_empty() {
        let (n, d) = every(&cores);
        out.push(f("no-model", Level::Broken, "An added costume has no complete model", format!("The game has nothing to fall back on for a new slot, so it crashes when that costume loads. Missing: {}.", show(&n)), d));
    }
    if !lost_tex.is_empty() {
        let (n, d) = every(&lost_tex);
        let added = d.iter().any(|x| slots::owner(&format!("{x}/x")).and_then(|o| o.1).map_or(false, |r| r.slot > 7));
        out.push(f("no-texture", if added { Level::Broken } else { Level::Warn }, format!("{} missing", plural(n.len(), "texture is", "textures are")),
            format!("Parts of the model will be a flat colour or a checkerboard. Missing: {}.", show(&n)), d));
    }
    if !lost_mat.is_empty() {
        let (n, d) = every(&lost_mat);
        out.push(f("no-material", Level::Warn, "Parts of the model will be invisible", format!("The model asks for materials its material file doesn't have: {}.", show(&n)), d));
    }
    if !lost_mesh.is_empty() {
        let (n, d) = every(&lost_mesh);
        out.push(f("no-mesh", Level::Warn, "Parts of the model aren't there", format!("The model lists pieces its mesh file doesn't have: {}. They won't show.", show(&n)), d));
    }
    if !halves.is_empty() {
        out.push(f("half-model", Level::Warn, "It replaces half of a model", "It has the mesh without the model list, or the other way round. The game pairs it with its own half, so pieces can vanish.", halves));
    }
}

/// The portrait kinds a costume has of its own.
pub const SLOT_PORTRAITS: &[u8] = &[0, 1, 2, 3, 4, 6];

fn portraits(s: &Scan, out: &mut Vec<Finding>) {
    let mut have: BTreeMap<(String, u16), BTreeSet<u8>> = BTreeMap::new();
    for x in s.files.iter().filter(|x| x.part == Part::Portrait) {
        if let (Some(r), Some(k)) = (&x.slot, x.path.split("chara_").nth(1).and_then(|t| t.split('/').next()).and_then(|t| t.parse().ok())) {
            have.entry((r.fighter.clone(), r.slot)).or_default().insert(k);
        }
    }
    for u in s.fighters() {
        if u.skin_slots.is_empty() || roster::find(&u.id).is_none() || u.id.starts_with("mii") {
            continue;
        }
        let with: BTreeSet<u16> = have.iter().filter(|((w, _), _)| *w == u.id).map(|((_, c), _)| *c).collect();
        let skins: BTreeSet<u16> = u.skin_slots.iter().copied().collect();
        // (only a costume that replaces the body: a weapon's recolour has no portrait to match)
        let bodies: BTreeSet<u16> = s.files.iter().filter(|x| x.path.contains("/model/body/") && x.fighter.as_deref() == Some(&u.id)).filter_map(|x| x.slot.as_ref().map(|r| r.slot)).collect();
        if !with.is_empty() && with.is_disjoint(&skins) {
            out.push(fixable(f("portrait-slot", Level::Warn, "Its portraits are for a different costume",
                format!("The skin is on {} {}, but its pictures are on {}. The select screen shows the wrong art for both.", u.name, roster::slots_text(&u.skin_slots), roster::slots_text(&with.iter().copied().collect::<Vec<_>>())), vec![]), "match-portraits"));
            continue;
        }
        let without: Vec<u16> = bodies.iter().copied().filter(|c| !with.contains(c)).collect();
        if !without.is_empty() {
            let added = without.iter().any(|c| *c > 7);
            let t = if with.is_empty() { "It has no portraits".to_string() } else { format!("{} has no portraits", roster::slots_text(&without)) };
            out.push(if added {
                f("no-portrait", Level::Warn, t, "The new costume shows blank pictures on the select screen and in matches.", vec![])
            } else {
                f("no-portrait", Level::Note, t, format!("The skin works. The select screen keeps showing {}'s original art for it.", u.name), vec![])
            });
        }
    }
}

fn paths(s: &Scan, arc: Option<&ArcIndex>, out: &mut Vec<Finding>) {
    let mut regions = vec![];
    let mut unknown_fighter = BTreeSet::new();
    let mut dead = BTreeSet::new();
    let (listed, shared) = match &s.config { Some(Ok(c)) => { let (l, sh) = config_files(c); (l.into_iter().collect::<HashSet<_>>(), sh) } _ => Default::default() };
    let new_fighters: HashSet<String> = match &s.config { Some(Ok(c)) => c["new-fighters"].as_object().into_iter().flatten().map(|(k, _)| k.to_lowercase()).collect(), _ => HashSet::new() };
    for x in &s.files {
        if x.region.as_deref().map_or(false, |r| r != "us_en") {
            regions.push(x.rel.clone());
            continue;
        }
        if let Some(who) = x.path.strip_prefix("fighter/").and_then(|r| r.split_once('/')).map(|r| r.0) {
            if roster::find(who).is_none() && !["common", "koopag", "miienemyf", "miienemys", "miienemyg", "ptrainer_low"].contains(&who) && !new_fighters.contains(who) {
                unknown_fighter.insert(who.to_string());
            }
        }
        let Some(a) = arc else { continue };
        let added = x.slot.as_ref().map_or(false, |r| r.slot > 7);
        // (ARCropolis adds any file under a costume's own folder to that costume)
        let extra = x.path.starts_with("fighter/") && x.slot.is_some() || matches!(x.part, Part::Effect | Part::Code | Part::Movie) || x.path.starts_with("ui/") && ext(&x.path) == "bntx" || leaf(&x.path).starts_with("0x") || matches!(ext(&x.path), "yml" | "motdiff" | "patch3audio" | "marker");
        if x.is_patch && !a.has(&x.target) && !s.files.iter().any(|y| y.path == x.target) {
            dead.insert(x.rel.clone());
        } else if !added && !extra && !x.is_patch && !a.has(&x.target) && !listed.contains(&x.target) && !shared.contains(&x.target) && s.plugins.is_empty() {
            dead.insert(x.rel.clone());
        }
    }
    if !unknown_fighter.is_empty() {
        out.push(f("fighter-name", Level::Warn, format!("The game has no fighter called {}", show(&unknown_fighter)), "Those files never load. It's a typing mistake in a folder's name, or a new fighter that needs another mod to work.", unknown_fighter.iter().map(|x| format!("fighter/{x}")).collect()));
    }
    if !dead.is_empty() {
        let all = dead.len() == s.files.len();
        out.push(f("unused", if all { Level::Broken } else { Level::Note }, if all { "None of its files match anything in the game".to_string() } else { format!("{} the game never asks for", plural(dead.len(), "file", "files")) },
            if all { "They're named or placed differently from the game's own, so nothing changes with this mod on." } else { "They're extra files or misnamed ones. The rest of the mod still loads." }, dead.into_iter().collect()));
    }
    if !regions.is_empty() {
        out.push(f("region", if regions.len() == s.files.len() { Level::Broken } else { Level::Note }, "Some text is for another language", "OpenSmash plays in US English, so these files are skipped.", regions));
    }
    let own_eff = s.files.iter().any(|x| x.part == Part::Effect && ext(&x.path) == "eff" && x.slot.is_some());
    let all_eff: Vec<String> = s.files.iter().filter(|x| x.part == Part::Effect && ext(&x.path) == "eff" && x.slot.is_none() && x.fighter.is_some()).map(|x| x.rel.clone()).collect();
    if !own_eff && !all_eff.is_empty() && !s.fighters().iter().all(|u| u.skin_slots.is_empty()) {
        out.push(f("all-effects", Level::Note, "Its effects show on every costume", "The game has one effects file for each fighter, so these replace it for all eight costumes, not only this skin's.", all_eff));
    }
}

/// What's left of the findings for a skin that goes over a fighter another mod adds: that mod has the files this one goes
/// without. Each of `added` is a mod's title, whether it's on, and its fighter.
pub fn over_added(v: Vec<Finding>, s: &Scan, added: &[(String, bool, crate::scan::Added)]) -> Vec<Finding> {
    let skins: Vec<(String, u16)> = s.fighters().into_iter().flat_map(|f| f.skin_slots.into_iter().map(move |c| (f.id.clone(), c))).collect();
    if !s.plugins.is_empty() || skins.is_empty() { return v; }
    let under: Option<Vec<_>> = skins.iter().map(|(f, c)| added.iter().filter(|a| a.2.has(f, *c)).max_by_key(|a| a.1)).collect();
    let Some(under) = under else { return v };
    let mut v: Vec<Finding> = v.into_iter().filter(|f| !["no-model", "half-model", "no-mesh", "no-material", "no-texture", "no-portrait"].contains(&f.id.as_str())).collect();
    if let Some(a) = under.iter().find(|a| !a.1) {
        v.push(f("asleep", Level::Warn, format!("It's a skin for {}, which is turned off", a.2.name), format!("Nothing of it shows until {} is on too.", a.0), vec![]));
        v.sort_by_key(|x| x.level);
    }
    v
}

/// The overall word for a mod.
pub fn verdict(v: &[Finding]) -> &'static str {
    match v.iter().map(|x| x.level).min() {
        Some(Level::Broken) => "broken",
        Some(Level::Warn) => "warn",
        _ => "ok",
    }
}

/// Reads one file's problem from disk (the UI's "check this file again").
pub fn problem_of(path: &Path) -> Option<String> {
    std::fs::read(path).ok().and_then(|d| file_problem(&path.to_string_lossy().replace('\\', "/").to_lowercase(), &d))
}
