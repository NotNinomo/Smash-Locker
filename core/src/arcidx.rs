use crate::{game::{quiet, Game}, hash::hash40};
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

/// Every file the player's game has, by path hash.
pub struct ArcIndex {
    rows: Vec<Row>,
    by_dir: HashMap<u64, Vec<u32>>,
}

#[derive(Clone, Copy)]
pub struct Row {
    pub path: u64,
    pub dir: u64,
    pub name: u64,
    pub size: u32,
    pub key: u32,
}

impl ArcIndex {
    pub fn load_or_make(game: &Game, helper: &Path) -> Result<ArcIndex> {
        let file = game.cache().join("arc_index.bin");
        let cfg = game.root.join("dump").join("modules").join("romfs.cfg");
        let newer = |a: &Path, b: &Path| -> bool {
            let t = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            matches!((t(a), t(b)), (Some(x), Some(y)) if x >= y)
        };
        // (the index belongs to one game version; OpenSmash rewrites romfs.cfg on every apply, so its size is what counts)
        let _ = (&cfg, newer);
        if !file.is_file() {
            std::fs::create_dir_all(file.parent().unwrap())?;
            let mut cmd = Command::new(game.python()?);
            cmd.arg(helper).arg(&game.root).arg("index").arg(&file).current_dir(&game.root);
            let out = quiet(&mut cmd).output().context("starting Python to index the game")?;
            if !out.status.success() {
                bail!("indexing the game's files: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or(""));
            }
        }
        Self::load(&file)
    }

    pub fn load(file: &Path) -> Result<ArcIndex> {
        let raw = std::fs::read(file)?;
        if raw.len() < 8 || &raw[..4] != b"LKR1" {
            bail!("the game file index is damaged");
        }
        let n = u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
        if raw.len() != 8 + n * 32 {
            bail!("the game file index is cut short");
        }
        let mut rows = Vec::with_capacity(n);
        let mut by_dir: HashMap<u64, Vec<u32>> = HashMap::new();
        for (i, r) in raw[8..].chunks_exact(32).enumerate() {
            let q = |o: usize| u64::from_le_bytes(r[o..o + 8].try_into().unwrap());
            let d = |o: usize| u32::from_le_bytes(r[o..o + 4].try_into().unwrap());
            let row = Row { path: q(0), dir: q(8), name: q(16), size: d(24), key: d(28) };
            if row.dir != 0 {
                by_dir.entry(row.dir).or_default().push(i as u32);
            }
            rows.push(row);
        }
        Ok(ArcIndex { rows, by_dir })
    }

    pub fn get_hash(&self, h: u64) -> Option<&Row> {
        self.rows.binary_search_by_key(&h, |r| r.path).ok().map(|i| &self.rows[i])
    }
    pub fn get(&self, path: &str) -> Option<&Row> {
        self.get_hash(hash40(path))
    }
    pub fn has(&self, path: &str) -> bool {
        self.get(path).is_some()
    }
    /// The files directly in a folder of the game (path without its last slash).
    pub fn dir(&self, dir: &str) -> impl Iterator<Item = &Row> {
        let a = self.by_dir.get(&hash40(dir)).or_else(|| self.by_dir.get(&hash40(&format!("{dir}/"))));
        a.into_iter().flatten().map(|i| &self.rows[*i as usize])
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}
