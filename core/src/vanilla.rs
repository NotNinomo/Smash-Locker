//! The game's own files and pictures, read from the player's copy when they are asked for and kept small.
use crate::{game::{quiet, Game}, tex};
use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Instant;

struct Live { child: Child, ask: ChildStdin, answer: BufReader<ChildStdout>, used: Instant }

pub struct Vanilla {
    game: Game,
    helper: PathBuf,
    live: Mutex<Option<Live>>,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Vanilla {
    pub fn new(game: &Game, helper: &Path) -> Vanilla {
        Vanilla { game: game.clone(), helper: std::path::absolute(helper).unwrap_or(helper.into()), live: Mutex::new(None) }
    }

    fn dir(&self) -> PathBuf {
        self.game.cache().join("game")
    }

    /// A file of the game's own, on disk.
    pub fn get(&self, path: &str) -> Option<PathBuf> {
        let to = self.dir().join(path.replace(':', ";"));
        let none = to.with_extension("none");
        if to.is_file() { return Some(to); }
        if none.is_file() { return None; }
        match self.ask(path) {
            Ok(true) => Some(to),
            Ok(false) => { let _ = std::fs::create_dir_all(none.parent()?).and_then(|_| std::fs::write(&none, b"")); None }
            Err(_) => None,
        }
    }

    fn ask(&self, path: &str) -> Result<bool> {
        let mut l = self.live.lock();
        for _ in 0..2 {
            if l.is_none() {
                std::fs::create_dir_all(self.dir())?;
                let mut c = Command::new(self.game.python()?);
                c.arg(&self.helper).arg(&self.game.root).arg("get").arg(self.dir()).current_dir(&self.game.root).env("PYTHONUTF8", "1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
                let mut child = quiet(&mut c).spawn()?;
                let (ask, answer) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
                *l = Some(Live { child, ask, answer, used: Instant::now() });
            }
            let v = l.as_mut().unwrap();
            v.used = Instant::now();
            let mut line = String::new();
            if writeln!(v.ask, "{path}").and_then(|_| v.ask.flush()).is_ok() && v.answer.read_line(&mut line).unwrap_or(0) > 0 {
                return Ok(line.starts_with("OK "));
            }
            *l = None;
        }
        Err(anyhow!("the game's files can't be read"))
    }

    /// Lets go of the game's files when nobody has asked for a while (OpenSmash can't update them otherwise).
    pub fn rest(&self) {
        if let Some(mut l) = self.live.try_lock() {
            if l.as_ref().map_or(false, |v| v.used.elapsed().as_secs() > 20) { *l = None; }
        }
    }
    pub fn stop(&self) {
        *self.live.lock() = None;
    }

    /// A game texture as a PNG at most `w` wide, kept in the cache.
    pub fn picture(&self, file: &Path, w: u32) -> Result<PathBuf> {
        let m = std::fs::metadata(file)?;
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (file, m.len(), m.modified().ok(), w).hash(&mut h);
        let out = self.game.cache().join("pictures").join(format!("{:016x}.png", h.finish()));
        if !out.is_file() {
            let d = std::fs::read(file)?;
            let im = tex::parse(&file.to_string_lossy().to_lowercase(), &d)?.rgba(w)?;
            let im = tex::fit(im, w);
            std::fs::create_dir_all(out.parent().unwrap())?;
            let tmp = out.with_extension(format!("{:?}.part", std::thread::current().id()).replace(['(', ')'], ""));
            im.save_with_format(&tmp, image::ImageFormat::Png)?;
            std::fs::rename(&tmp, &out)?;
        }
        Ok(out)
    }
}

pub fn tree_size(p: &Path) -> u64 {
    walkdir::WalkDir::new(p).into_iter().flatten().filter(|e| e.file_type().is_file()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}
