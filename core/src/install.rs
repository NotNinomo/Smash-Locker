//! Unpacking archives, and finding the mods in them.
use crate::{game::Game, scan};
use anyhow::{anyhow, bail, Context, Result};
use rayon::prelude::*;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const MOST: u64 = 24 << 30;

/// An archive's path made safe: nothing absolute, nothing that climbs out, no names Windows can't have.
pub fn safe_rel(name: &str) -> Option<PathBuf> {
    let n = name.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in n.split('/') {
        let p = part.trim_end_matches([' ', '.']);
        if part == "." || part.is_empty() { continue; }
        if part == ".." || p.is_empty() { return None; }
        if out.as_os_str().is_empty() && part.len() == 2 && part.ends_with(':') { return None; }
        // ("stream:" and "prebuilt:" are the game's own folders; on disk they have a semicolon)
        let p: String = p.chars().map(|c| if c == ':' { ';' } else if c.is_control() || "<>\"|?*".contains(c) { '_' } else { c }).collect();
        let stem = p.split('.').next().unwrap_or("").to_ascii_uppercase();
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit() {
            return None;
        }
        out.push(p);
    }
    (!out.as_os_str().is_empty() && out.components().all(|c| matches!(c, Component::Normal(_)))).then_some(out)
}

pub fn safe_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        let ok = c.is_alphanumeric() || " _.()+&'-".contains(c);
        if ok { out.push(c) } else if !out.ends_with('_') { out.push('_') }
    }
    let t: String = out.chars().take(80).collect();
    let t = t.trim_matches([' ', '.']).to_string();
    if t.is_empty() { "mod".into() } else { t }
}

pub struct Watch<'a> {
    pub stop: &'a AtomicBool,
    pub done: AtomicU64,
    pub tell: &'a (dyn Fn(u64, u64) + Sync),
}

impl Watch<'_> {
    fn add(&self, n: u64, total: u64) -> Result<()> {
        if self.stop.load(Ordering::Relaxed) { bail!("stopped"); }
        let d = self.done.fetch_add(n, Ordering::Relaxed) + n;
        if d > MOST { bail!("it unpacks to more than 24 GB, so it was stopped"); }
        (self.tell)(d, total);
        Ok(())
    }
}

fn put(r: &mut dyn Read, to: &Path, w: &Watch, total: u64) -> Result<()> {
    if let Some(d) = to.parent() { std::fs::create_dir_all(d)?; }
    let mut f = std::fs::File::create(to).with_context(|| format!("writing {}", to.display()))?;
    let mut buf = vec![0u8; 1 << 18];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 { return Ok(()); }
        f.write_all(&buf[..n])?;
        w.add(n as u64, total)?;
    }
}

fn zip(file: &Path, dest: &Path, w: &Watch) -> Result<()> {
    let open = || -> Result<zip::ZipArchive<std::io::BufReader<std::fs::File>>> { Ok(zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(file)?))?) };
    let mut a = open()?;
    let mut list = vec![];
    let mut total = 0;
    for i in 0..a.len() {
        let e = a.by_index_raw(i)?;
        if e.encrypted() { bail!("it's locked with a password, so it can't be opened here"); }
        if e.is_dir() || e.is_symlink() { continue; }
        if let Some(p) = safe_rel(e.name()) { total += e.size(); list.push((i, p)); }
    }
    let lanes = 6.min(list.len().max(1));
    (0..lanes).into_par_iter().try_for_each(|lane| -> Result<()> {
        let mut a = open()?;
        for (i, p) in list.iter().skip(lane).step_by(lanes) {
            put(&mut a.by_index(*i)?, &dest.join(p), w, total)?;
        }
        Ok(())
    })
}

fn seven(file: &Path, dest: &Path, w: &Watch) -> Result<()> {
    let mut r = sevenz_rust2::ArchiveReader::open(file, sevenz_rust2::Password::empty()).map_err(locked)?;
    let total = r.archive().files.iter().map(|f| f.size()).sum();
    let mut bad: Option<anyhow::Error> = None;
    let out = r.for_each_entries(|e, data| {
        if e.is_directory() { return Ok(true); }
        let went = match safe_rel(e.name()) {
            Some(p) => put(data, &dest.join(p), w, total),
            None => std::io::copy(data, &mut std::io::sink()).map(|_| ()).map_err(Into::into),
        };
        Ok(match went { Ok(()) => true, Err(x) => { bad = Some(x); false } })
    });
    if let Some(x) = bad { return Err(x); }
    out.map_err(locked)
}

fn locked(e: sevenz_rust2::Error) -> anyhow::Error {
    let t = e.to_string();
    if t.to_lowercase().contains("password") { anyhow!("it's locked with a password, so it can't be opened here") } else { { let _ = t; anyhow!("the archive is damaged or was cut short. Download it again") } }
}

fn rar(file: &Path, dest: &Path, w: &Watch) -> Result<()> {
    let total = unrar::Archive::new(file).open_for_listing().map_err(|_| anyhow!("the archive is damaged or was cut short. Download it again"))?.flatten().map(|e| e.unpacked_size as u64).sum();
    let mut a = unrar::Archive::new(file).open_for_processing().map_err(|_| anyhow!("the archive is damaged or was cut short. Download it again"))?;
    while let Some(h) = a.read_header().map_err(|_| anyhow!("the archive is damaged or was cut short. Download it again"))? {
        let e = h.entry();
        if e.is_encrypted() { bail!("it's locked with a password, so it can't be opened here"); }
        let size = e.unpacked_size as u64;
        let to = if e.is_file() { safe_rel(&e.filename.to_string_lossy()) } else { None };
        a = match to {
            Some(p) => {
                let to = dest.join(p);
                std::fs::create_dir_all(to.parent().unwrap())?;
                let n = h.extract_to(&to).map_err(|_| anyhow!("the archive is damaged or was cut short. Download it again"))?;
                w.add(size, total)?;
                n
            }
            None => h.skip().map_err(|_| anyhow!("the archive is damaged or was cut short. Download it again"))?,
        };
    }
    Ok(())
}

pub fn is_archive(p: &Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("zip" | "7z" | "rar"))
}

/// Unpacks an archive (told by what it holds, not its name) into the empty folder `dest`.
pub fn unpack(file: &Path, dest: &Path, w: &Watch) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let mut head = [0u8; 8];
    let n = std::fs::File::open(file).with_context(|| format!("{} can't be opened", file.display()))?.read(&mut head)?;
    match &head[..n] {
        h if h.starts_with(b"PK\x03\x04") => zip(file, dest, w).map_err(|e| match e.downcast_ref::<zip::result::ZipError>() { Some(_) => anyhow!("the archive is damaged or was cut short. Download it again"), None => e }),
        h if h.starts_with(b"7z\xBC\xAF\x27\x1C") => seven(file, dest, w),
        h if h.starts_with(b"Rar!\x1A\x07") => rar(file, dest, w),
        h if h.starts_with(b"<!DOC") || h.starts_with(b"<html") => bail!("it's a web page, not an archive: the download didn't work"),
        h if h.starts_with(b"PK\x05\x06") => bail!("the archive is empty"),
        _ => bail!("it isn't a .zip, .7z or .rar"),
    }?;
    // an archive with nothing in it but another one
    let inside: Vec<PathBuf> = walkdir::WalkDir::new(dest).max_depth(3).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.into_path()).collect();
    if inside.len() <= 3 && scan::find_roots(dest).is_empty() {
        for a in inside.iter().filter(|p| is_archive(p)) {
            let to = a.with_extension("");
            let to = if to.exists() { a.with_extension("x") } else { to };
            unpack(a, &to, w)?;
            std::fs::remove_file(a)?;
        }
    }
    Ok(())
}

pub fn copy_dir(src: &Path, dest: &Path, w: &Watch) -> Result<()> {
    let files: Vec<_> = walkdir::WalkDir::new(src).into_iter().flatten().filter(|e| e.file_type().is_file()).collect();
    let total = files.iter().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum();
    files.par_iter().try_for_each(|e| put(&mut std::fs::File::open(e.path())?, &dest.join(e.path().strip_prefix(src)?), w, total))
}

/// One mod found in what was unpacked.
#[derive(Clone, Debug)]
pub struct Found {
    pub root: PathBuf,
    /// The folder's name in the archive.
    pub leaf: String,
}

/// The mods in an unpacked archive: each folder laid out as the game's, or a lone code plugin.
pub fn find(top: &Path) -> Result<Vec<Found>> {
    let mut roots = scan::find_roots(top);
    if roots.is_empty() {
        let nro: Vec<PathBuf> = walkdir::WalkDir::new(top).into_iter().flatten().filter(|e| e.file_name().to_string_lossy().to_lowercase().ends_with(".nro")).map(|e| e.into_path()).collect();
        if nro.is_empty() {
            bail!("there's no mod in it: no folder is laid out as the game's (fighter, ui, sound, stage)");
        }
        // (skyline/plugins/x.nro, as mods for a console ship them)
        roots.push(if nro.len() == 1 { nro[0].parent().unwrap().to_path_buf() } else { top.to_path_buf() });
    }
    // a mod inside another mod's folder comes out of it
    let mut out = vec![];
    for (i, r) in roots.iter().enumerate().rev() {
        let mut root = r.clone();
        if roots[..i].iter().any(|o| r.starts_with(o) && r != o) {
            root = top.join(format!("_inner{i}")).join(r.file_name().unwrap());
            std::fs::create_dir_all(root.parent().unwrap())?;
            std::fs::rename(r, &root)?;
        }
        out.push(Found { leaf: r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), root });
    }
    out.reverse();
    Ok(out)
}

/// Files that are only an archive tool's or an editor's litter.
pub fn tidy(root: &Path) {
    for e in walkdir::WalkDir::new(root).contents_first(true).into_iter().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if e.file_type().is_file() && (matches!(n.as_str(), "thumbs.db" | "desktop.ini" | ".ds_store") || n.starts_with("._")) {
            let _ = std::fs::remove_file(e.path());
        } else if e.file_type().is_dir() && n == "__macosx" {
            let _ = crate::boot::remove_tree(e.path());
        }
    }
}

pub fn staging(g: &Game) -> PathBuf {
    g.locker().join("staging")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(safe_rel("../../evil.txt"), None);
        assert_eq!(safe_rel("C:/x"), None);
        assert_eq!(safe_rel("a/../../b"), None);
        assert_eq!(safe_rel("/abs/x"), Some(PathBuf::from("abs/x")));
        assert_eq!(safe_rel("m/stream:/sound/a.b"), Some(PathBuf::from("m/stream;/sound/a.b")));
        assert_eq!(safe_rel("a/nul.txt"), None);
        assert_eq!(safe_name("Fighter: Sonic [c02] / x"), "Fighter_ Sonic _c02_ _ x");
    }
}
