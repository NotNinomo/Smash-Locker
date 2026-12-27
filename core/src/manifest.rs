//! mods/mods.json: which mods are on and in what order. OpenSmash's launcher, its mod page and this app all
//! share it, so it is read again before every change and unknown fields are kept.
use crate::game::Game;
use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Manifest {
    pub doc: Value,
}

fn file(game: &Game) -> PathBuf {
    game.mods().join("mods.json")
}

impl Manifest {
    /// As OpenSmash's Tree.load: folders that appeared come in turned off, entries whose folder is gone go.
    pub fn load(game: &Game) -> Result<Manifest> {
        let f = file(game);
        let mut doc: Value = match std::fs::read(&f) {
            Ok(raw) => {
                let raw = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw);
                serde_json::from_slice(raw).with_context(|| format!("{} can't be read", f.display()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
            Err(e) => return Err(e).with_context(|| format!("{} can't be opened", f.display())),
        };
        if !doc.is_object() {
            doc = json!({});
        }
        let o = doc.as_object_mut().unwrap();
        if !o.get("order").map_or(false, Value::is_array) {
            o.insert("order".into(), json!([]));
        }
        if !o.get("mods").map_or(false, Value::is_object) {
            o.insert("mods".into(), json!({}));
        }
        o.entry("code_patches").or_insert(json!(true));
        let mut here: Vec<String> = vec![];
        if let Ok(rd) = std::fs::read_dir(game.mods()) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if !n.starts_with('.') && !n.ends_with(".hdr-old") && e.path().is_dir() {
                    here.push(n);
                }
            }
        }
        here.sort_by_key(|n| n.to_lowercase());
        let mut m = Manifest { doc };
        let order: Vec<String> = m.order().into_iter().filter(|n| here.contains(n)).collect();
        let mut mods = Map::new();
        for n in &here {
            mods.insert(n.clone(), m.entry(n).cloned().unwrap_or(json!({"enabled": false})));
        }
        let mut full = order.clone();
        full.extend(here.iter().filter(|n| !order.contains(n)).cloned());
        m.doc["mods"] = Value::Object(mods);
        m.doc["order"] = json!(full);
        Ok(m)
    }

    pub fn save(&self, game: &Game) -> Result<()> {
        let f = file(game);
        let tmp = game.mods().join("mods.json.locker-tmp");
        let mut out = vec![];
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
        serde::Serialize::serialize(&self.doc, &mut ser)?;
        std::fs::write(&tmp, &out)?;
        std::fs::rename(&tmp, &f).with_context(|| format!("writing {}", f.display()))?;
        Ok(())
    }

    /// Read, change, write.
    pub fn update<T>(game: &Game, change: impl FnOnce(&mut Manifest) -> Result<T>) -> Result<T> {
        let mut m = Manifest::load(game)?;
        let out = change(&mut m)?;
        m.save(game)?;
        Ok(out)
    }

    pub fn order(&self) -> Vec<String> {
        self.doc["order"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
    }
    pub fn set_order(&mut self, order: Vec<String>) {
        let old = self.order();
        let mut out: Vec<String> = vec![];
        for n in order.into_iter().filter(|n| old.contains(n)) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out.extend(old.into_iter().filter(|n| !out.contains(n)).collect::<Vec<_>>());
        self.doc["order"] = json!(out);
    }
    pub fn entry(&self, name: &str) -> Option<&Value> {
        self.doc["mods"].get(name)
    }
    pub fn entry_mut(&mut self, name: &str) -> &mut Map<String, Value> {
        let mods = self.doc["mods"].as_object_mut().unwrap();
        let e = mods.entry(name.to_string()).or_insert(json!({"enabled": false}));
        if !e.is_object() {
            *e = json!({"enabled": false});
        }
        e.as_object_mut().unwrap()
    }
    pub fn add(&mut self, name: &str, entry: Value) {
        self.doc["mods"][name] = entry;
        let mut o = self.order();
        if !o.iter().any(|n| n == name) {
            o.push(name.to_string());
            self.doc["order"] = json!(o);
        }
    }
    pub fn remove(&mut self, name: &str) {
        self.doc["mods"].as_object_mut().unwrap().shift_remove(name);
        let o: Vec<String> = self.order().into_iter().filter(|n| n != name).collect();
        self.doc["order"] = json!(o);
    }
    pub fn enabled(&self, name: &str) -> bool {
        self.entry(name).and_then(|e| e["enabled"].as_bool()).unwrap_or(false)
    }
    pub fn set_enabled(&mut self, name: &str, on: bool) {
        self.entry_mut(name).insert("enabled".into(), json!(on));
    }
    /// The mods the game would run, in order (a later one wins).
    pub fn active(&self) -> Vec<String> {
        self.order().into_iter().filter(|n| self.enabled(n)).collect()
    }
}
