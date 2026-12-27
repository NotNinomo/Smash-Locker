//! Changing a mod: which costume its skin goes on, and which of its parts are kept. The author's own files are
//! never written to: every edit is made again from the untouched original, with hard links instead of copies.
use crate::{arcidx::ArcIndex, check, game::Game, hash::{hash40, join}, parts_table::PARTS, prcx, roster, scan::{self, Part}, slots};
use anyhow::{bail, Context, Result};
use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Move {
    pub fighter: String,
    pub from: u16,
    /// None: this costume is left out.
    pub to: Option<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Edit {
    #[serde(default)]
    pub moves: Vec<Move>,
    /// Part ids left out ("voice", "victory"...).
    #[serde(default)]
    pub off: Vec<String>,
}

impl Edit {
    pub fn is_none(&self) -> bool {
        self.off.is_empty() && self.moves.iter().all(|m| m.to == Some(m.from))
    }
    fn to(&self, fighter: &str, slot: u16) -> Option<u16> {
        self.moves.iter().find(|m| m.fighter == fighter && m.from == slot).map_or(Some(slot), |m| m.to)
    }
}

/// What the game loads with each costume (arc_helper.py slots): folder -> [path, folder, name, extension].
pub struct SlotMap(pub HashMap<String, Vec<[u64; 4]>>);

impl SlotMap {
    pub fn load(file: &Path) -> Result<SlotMap> {
        let v: HashMap<String, Vec<[String; 4]>> = serde_json::from_slice(&std::fs::read(file)?)?;
        let n = |s: &String| u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or(0);
        Ok(SlotMap(v.into_iter().map(|(k, r)| (k, r.iter().map(|x| [n(&x[0]), n(&x[1]), n(&x[2]), n(&x[3])]).collect())).collect()))
    }
}

pub struct Ctx<'a> {
    pub game: &'a Game,
    pub arc: Option<&'a ArcIndex>,
    pub slots: Option<&'a SlotMap>,
    /// Gets files of the game's own into the cache: the paths asked for -> where they are.
    pub vanilla: &'a (dyn Fn(&[String]) -> HashMap<String, PathBuf> + Sync),
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub kept: usize,
    pub moved: usize,
    pub left_out: usize,
    pub notes: Vec<String>,
}

pub fn link(from: &Path, to: &Path) -> Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    if std::fs::hard_link(from, to).is_err() {
        std::fs::copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    }
    Ok(())
}

fn all_files(root: &Path) -> Vec<(String, PathBuf)> {
    walkdir::WalkDir::new(root).into_iter().flatten().filter(|e| e.file_type().is_file())
        .map(|e| (e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), e.path().to_path_buf()))
        .collect()
}

/// The path with the edit made, or None when the edit leaves it out.
fn moved(path: &str, e: &Edit) -> Option<String> {
    match slots::owner(path) {
        Some((_, Some(r))) => e.to(&r.fighter, r.slot).map(|to| if to == r.slot { path.to_string() } else { slots::with_slot(path, &r, to) }),
        _ => Some(path.to_string()),
    }
}

fn part_off(path: &str, e: &Edit) -> bool {
    e.off.contains(&scan::part_of(&scan::arc_path(path).to_lowercase()).id())
}

fn edit_config(c: &Value, e: &Edit) -> Value {
    let one = |s: &str| -> Option<String> { if part_off(s, e) && s.contains('.') { None } else { moved(s, e) } };
    let mut out = Map::new();
    for (k, v) in c.as_object().into_iter().flatten() {
        let nv = match v {
            Value::Array(a) => Value::Array(a.iter().filter_map(|x| match x { Value::String(s) => one(s).map(Value::String), x => Some(x.clone()) }).collect()),
            Value::Object(m) => {
                let shares = k.starts_with("share") || k == "new-shared-files";
                let mut o = Map::new();
                for (a, b) in m {
                    // (a share's source is a game file or another costume's: it only moves when this mod's own files do)
                    let na = if shares {
                        match slots::owner(a) { Some((_, Some(r))) if r.slot < 8 => Some(a.clone()), _ => moved(a, e) }
                    } else { one(a) };
                    let Some(na) = na else { continue };
                    let nb = match b {
                        Value::String(s) if k == "new-dir-infos-base" => match slots::owner(s) { Some((_, Some(r))) if r.slot < 8 => Some(b.clone()), _ => moved(s, e).map(Value::String) },
                        Value::String(s) => one(s).map(Value::String),
                        Value::Array(x) => Some(Value::Array(x.iter().filter_map(|y| match y { Value::String(s) => one(s).map(Value::String), y => Some(y.clone()) }).collect())),
                        b => Some(b.clone()),
                    };
                    if let Some(nb) = nb {
                        if !(nb.as_array().map_or(false, |x| x.is_empty()) && !b.as_array().map_or(true, |x| x.is_empty())) {
                            o.insert(na, nb);
                        }
                    }
                }
                Value::Object(o)
            }
            v => v.clone(),
        };
        out.insert(k.clone(), nv);
    }
    Value::Object(out)
}

/// A costume's name and portrait place in ui_chara_db patches go by its number too (n01_index, c01_group...).
fn edit_db_text(t: &str, e: &Edit) -> String {
    static RX: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(")(n|c|characall_label_c)(\d\d)(_index|_group|)(")"#).unwrap());
    let map: BTreeMap<u16, u16> = e.moves.iter().filter_map(|m| m.to.map(|t| (m.from, t))).collect();
    RX.replace_all(t, |c: &Captures| {
        let n: u16 = c[3].parse().unwrap_or(0);
        let ok = (&c[2] == "characall_label_c") == c[4].is_empty();
        match map.get(&n) { Some(to) if ok => format!("{}{}{to:02}{}{}", &c[1], &c[2], &c[4], &c[5]), _ => c[0].to_string() }
    }).to_string()
}

/// The names a fighter's folders and sound files go by, by hash.
fn names_of(folder: &str, base: u16) -> HashMap<u64, String> {
    let mut out = HashMap::new();
    let c = format!("c{base:02}");
    let mut add = |s: String| { out.insert(hash40(&s), s); };
    let listed: Vec<&str> = PARTS.iter().find(|p| p.0 == folder).map(|p| p.1.split(' ').collect()).unwrap_or_default();
    for part in listed.iter().copied().chain(["body"]) {
        for k in ["model", "motion"] {
            add(format!("fighter/{folder}/{k}/{part}/{c}/"));
        }
    }
    add(format!("camera/fighter/{folder}/{c}/"));
    for k in ["cap", "bullet", "gun", "tank", "gimmick", "weapon", "sword"] {
        for m in ["model", "motion"] {
            add(format!("fighter/kirby/{m}/copy_{folder}_{k}/{c}/"));
        }
    }
    add("sound/bank/fighter/".into());
    add("sound/bank/fighter_voice/".into());
    for x in ["nus3audio", "nus3bank", "tonelabel", "nus3conf"] {
        for s in [format!("se_{folder}_{c}"), format!("vc_{folder}_{c}"), format!("vc_{folder}_cheer_{c}"), format!("vc_{folder}_{c}_cheer")] {
            add(format!("{s}.{x}"));
        }
    }
    out
}

const EXTS: &[&str] = &["nutexb", "numshb", "numdlb", "numatb", "nusktb", "nuanmb", "nuhlpb", "numshexb", "nusrcmdlb", "xmb", "prc", "bin", "nus3audio", "nus3bank",
    "tonelabel", "nus3conf", "adjb", "bntx", "shpcanim", "sli", "lc", "yml", "marker"];

/// What config.json needs so that costume `to` exists: its folders, and the game's costume `base` for every file
/// the mod doesn't bring itself.
fn add_slot(cfg: &mut Value, folder: &str, base: u16, to: u16, own: &HashSet<String>, map: &SlotMap, report: &mut Report) {
    let names = names_of(folder, base);
    let exts: HashMap<u64, &str> = EXTS.iter().map(|x| (hash40(x), *x)).collect();
    let hex = |h: u64| format!("0x{h:010x}");
    let own_h: HashSet<u64> = own.iter().map(|p| hash40(p)).collect();
    for k in ["new-dir-infos"] {
        if !cfg[k].is_array() { cfg[k] = json!([]); }
    }
    for k in ["new-dir-infos-base", "new-dir-files", "share-to-vanilla"] {
        if !cfg[k].is_object() { cfg[k] = json!({}); }
    }
    let mut unnamed = 0;
    for sub in ["", "camera/", "result/", "movie/", "kirbycopy/"] {
        let Some(rows) = map.0.get(&format!("fighter/{folder}/{sub}c{base:02}")) else { continue };
        let dir = format!("fighter/{folder}/{sub}c{to:02}");
        let infos = cfg["new-dir-infos"].as_array_mut().unwrap();
        if !infos.iter().any(|v| v.as_str() == Some(&dir)) {
            infos.push(json!(dir));
        }
        let kids: &[&str] = match sub { "" => &["cmn", "camera"], "kirbycopy/" => &["bodymotion", "cmn", "sound"], _ => &[] };
        for kid in kids {
            cfg["new-dir-infos-base"][format!("{dir}/{kid}")] = json!(format!("fighter/{folder}/{sub}c00/{kid}"));
        }
        let mut list: BTreeSet<String> = cfg["new-dir-files"][&dir].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        let had: HashSet<u64> = list.iter().map(|s| if s.starts_with("0x") { u64::from_str_radix(&s[2..], 16).unwrap_or(0) } else { hash40(s) }).collect();
        for [path, parent, name, ext] in rows {
            // the same file for the new costume: the number is in the folder's name, or in the file's
            let Some(pdir) = names.get(parent) else { unnamed += 1; continue };
            let from = format!("c{base:02}");
            let (np, nn): (String, Option<String>) = if pdir.ends_with(&format!("/{from}/")) {
                (format!("{}c{to:02}/", &pdir[..pdir.len() - from.len() - 1]), None)
            } else {
                match names.get(name) { Some(n) => (pdir.clone(), Some(n.replace(&from, &format!("c{to:02}")))), None => { unnamed += 1; continue } }
            };
            let nh = nn.as_ref().map_or(*name, |n| hash40(n));
            let full = join(hash40(&np), nh);
            if !had.contains(&full) {
                list.insert(match &nn { Some(n) => format!("{np}{n}"), None => hex(full) });
            }
            if own_h.contains(&full) {
                continue;
            }
            let target = match (&nn, exts.get(ext)) {
                (Some(n), _) => json!(format!("{np}{n}")),
                (None, e) => json!({"file-name": hex(*name), "parent": np.trim_end_matches('/'), "extension": e.map(|x| x.to_string()).unwrap_or(hex(*ext))}),
            };
            let key = hex(*path);
            let e = &mut cfg["share-to-vanilla"][&key];
            match e {
                Value::Array(a) => a.push(target),
                Value::Null => *e = json!([target]),
                old => { let o = old.take(); *old = json!([o, target]); }
            }
        }
        // (the mod's own files of this costume are listed whether or not the game's costume has them)
        for p in own.iter().filter(|p| match sub {
            "" => p.starts_with(&format!("fighter/{folder}/")) || p.starts_with("sound/bank/fighter") && p.contains(&format!("_{folder}_")),
            "camera/" => p.starts_with(&format!("camera/fighter/{folder}/")),
            "kirbycopy/" => p.starts_with(&format!("fighter/kirby/model/copy_{folder}_")),
            _ => false,
        } && slots::owner(p).and_then(|o| o.1).map_or(false, |r| r.slot == to)) {
            if !had.contains(&hash40(p)) && !list.contains(&hex(hash40(p))) {
                list.insert(p.clone());
            }
        }
        cfg["new-dir-files"][&dir] = json!(list);
    }
    if unnamed > 0 {
        report.notes.push(format!("{folder}: {unnamed} minor files of the game's couldn't be given to the new costume"));
    }
}

/// Why a mod with a plugin can't be edited.
pub const LOCKED: &str = "it has its own code, which only works with its files where they are";

/// Writes the mod `original`, edited, into the empty folder `dest`.
pub fn render(ctx: &Ctx, original: &Path, e: &Edit, dest: &Path) -> Result<Report> {
    let s = scan::scan(original)?;
    // (code looks for its files by number: Shadow's asks for c66 to c73)
    if !s.plugins.is_empty() && !e.is_none() { bail!("{LOCKED}"); }
    let mut report = Report::default();
    // two costumes can't land on one number
    for u in s.fighters() {
        let mut seen: BTreeMap<u16, u16> = BTreeMap::new();
        for from in &u.slots {
            if let Some(to) = e.to(&u.id, *from) {
                if let Some(other) = seen.insert(to, *from) {
                    bail!("c{other:02} and c{from:02} would both go on {} c{to:02}. Give them different costumes, or leave one out", u.name);
                }
            }
        }
    }
    std::fs::create_dir_all(dest)?;
    let mut own: HashSet<String> = HashSet::new();
    for (rel, full) in all_files(original) {
        let low = scan::arc_path(&rel).to_lowercase();
        let top = low.split('/').next().unwrap_or("");
        let game_file = low.contains('/') && scan::TOP.iter().any(|t| t.replace(';', ":") == top);
        if low.ends_with(".nro") && !low.starts_with("prebuilt:") {
            if e.off.contains(&Part::Code.id()) { report.left_out += 1; continue; }
        } else if game_file && part_off(&rel, e) {
            report.left_out += 1;
            continue;
        }
        if low == "config.json" {
            continue;
        }
        let Some(to) = (if game_file { moved(&rel, e) } else { Some(rel.clone()) }) else { report.left_out += 1; continue };
        if to != rel { report.moved += 1; }
        report.kept += 1;
        let out = dest.join(&to);
        if low.contains("ui_chara_db") && low.ends_with("xml") && e.moves.iter().any(|m| m.to != Some(m.from)) {
            let t = check::decode_text(&std::fs::read(&full)?);
            let t = Regex::new(r#"encoding="[^"]*""#).unwrap().replace(&t, "encoding=\"utf-8\"").to_string();
            std::fs::create_dir_all(out.parent().unwrap())?;
            std::fs::write(&out, edit_db_text(&t, e))?;
        } else {
            link(&full, &out)?;
        }
        own.insert(scan::arc_path(&to).to_lowercase());
    }
    let had = matches!(s.config, Some(Ok(_)));
    let mut cfg = match &s.config {
        Some(Ok(c)) => edit_config(c, e),
        Some(Err(_)) => bail!("its config.json is damaged, so its costume can't be changed"),
        None => json!({}),
    };
    let mut needs = had;
    for m in &e.moves {
        let Some(to) = m.to.filter(|t| *t > 7 && *t != m.from) else { continue };
        let map = ctx.slots.context("still reading the game's files. Try again in a few seconds")?;
        let base = if m.from < 8 { m.from } else { 0 };
        let Some(fi) = roster::find(&m.fighter) else { bail!("{} isn't one of the game's fighters, so it can't have extra costumes", m.fighter) };
        if m.from < 8 {
            for folder in fi.folders {
                add_slot(&mut cfg, folder, base, to, &own, map, &mut report);
            }
            needs = true;
        }
        // a new costume shows blank pictures unless it has its own: the game's art for the ones the mod hasn't
        let mut want: Vec<(String, String)> = vec![];
        for ui in fi.ui {
            for k in check::SLOT_PORTRAITS {
                for top in ["replace", "replace_patch"] {
                    let v = format!("ui/{top}/chara/chara_{k}/chara_{k}_{ui}_{base:02}.bntx");
                    let n = format!("ui/{top}/chara/chara_{k}/chara_{k}_{ui}_{to:02}.bntx");
                    if ctx.arc.map_or(false, |a| a.has(&v)) && !own.contains(&n) {
                        want.push((v, n));
                    }
                }
            }
        }
        if !want.is_empty() && !e.off.contains(&Part::Portrait.id()) || own.is_empty() {
            let got = (ctx.vanilla)(&want.iter().map(|w| w.0.clone()).collect::<Vec<_>>());
            let mut n = 0;
            for (v, to) in &want {
                if let Some(p) = got.get(v) {
                    std::fs::create_dir_all(dest.join(to).parent().unwrap())?;
                    std::fs::copy(p, dest.join(to))?;
                    n += 1;
                }
            }
            if n > 0 {
                report.notes.push(format!("{} original portrait{} added for the new costume", n, if n == 1 { "" } else { "s" }));
            }
        }
    }
    if needs {
        // (files known by hash alone need ARCropolis' long form, which OpenSmash's own look through new-dir-files stops
        // at. It takes a config with the other spelling as it is, and nothing is left for it to add)
        let long = cfg["share-to-vanilla"].as_object().into_iter().flatten().any(|(_, v)| v.as_array().into_iter().flatten().any(Value::is_object));
        if long {
            let o = cfg.as_object_mut().unwrap();
            if let Some(v) = o.shift_remove("new-dir-files") { o.insert("new_dir_files".into(), v); }
        }
        std::fs::write(dest.join("config.json"), serde_json::to_vec_pretty(&cfg)?)?;
    }
    if report.kept == 0 {
        bail!("that would leave nothing in the mod");
    }
    Ok(report)
}

/// The numbers of costumes each fighter needs for the added slots `used` (fighter id -> slots) and the patch for them.
pub fn costume_counts(db: &prcx::P, used: &BTreeMap<String, BTreeSet<u16>>) -> Vec<(usize, i64)> {
    let mut rows = BTreeMap::new();
    for (who, slots) in used {
        let Some(top) = slots.iter().filter(|s| **s > 7).max() else { continue };
        let Some(fi) = roster::find(who) else { continue };
        for ui in fi.ui.iter().chain(fi.folders) {
            if let Some((i, n)) = prcx::chara_row(db, ui) {
                if n <= *top as i64 {
                    rows.insert(i, *top as i64 + 1);
                }
            }
        }
    }
    rows.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_moves() {
        let e = Edit { moves: vec![Move { fighter: "luigi".into(), from: 1, to: Some(4) }], off: vec!["voice".into()] };
        let c = json!({"new-dir-files": {"fighter/luigi/c01": ["fighter/luigi/model/body/c01/a.nutexb", "sound/bank/fighter_voice/vc_luigi_c01.nus3audio"], "fighter/mario/c01": ["fighter/mario/model/body/c01/a.nutexb"]},
            "share-to-vanilla": {"fighter/luigi/model/body/c01/x.nutexb": ["fighter/luigi/model/body/c01/y.nutexb"]}});
        let o = edit_config(&c, &e);
        assert_eq!(o["new-dir-files"]["fighter/luigi/c04"], json!(["fighter/luigi/model/body/c04/a.nutexb"]));
        assert_eq!(o["new-dir-files"]["fighter/mario/c01"], json!(["fighter/mario/model/body/c01/a.nutexb"]));
        assert_eq!(o["share-to-vanilla"]["fighter/luigi/model/body/c01/x.nutexb"], json!(["fighter/luigi/model/body/c04/y.nutexb"]));
        assert_eq!(edit_db_text(r#"<ubyte hash="n01_index">8</ubyte><hash40 hash="characall_label_c01">x</hash40><byte hash="c02_index">1</byte>"#, &e),
            r#"<ubyte hash="n04_index">8</ubyte><hash40 hash="characall_label_c04">x</hash40><byte hash="c02_index">1</byte>"#);
    }
}
