//! Pictures and models by what they show: a fighter's costume, from a mod or from the game.
use crate::{model3d, ops::Locker, roster, scan::{Added, Scan}};
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

impl Locker {
    /// The fighter an id stands for: one of the game's, or the one an added fighter runs on.
    fn fighter(&self, id: &str) -> Option<&'static roster::Fighter> {
        roster::find(id).or_else(|| roster::find(&self.added.lock().iter().find(|a| a.2.id == id)?.2.base))
    }

    /// A costume's portrait as a PNG: the mod's own, or None when it has none. `own` is the fighter the mod adds, for one
    /// that isn't installed yet.
    pub fn mod_portrait(&self, root: &Path, own: Option<&Added>, fighter: &str, slot: u16, kinds: &[u8], w: u32) -> Option<PathBuf> {
        let mut names: Vec<(String, u16)> = own.into_iter().chain(self.added.lock().iter().map(|a| &a.2)).filter(|a| a.id == fighter || a.has(fighter, slot)).map(|a| (a.id.clone(), a.portrait(slot))).collect();
        names.extend(roster::find(fighter).into_iter().flat_map(|f| f.ui).map(|u| (u.to_string(), slot)));
        for k in kinds {
            for (ui, slot) in &names {
                for top in ["replace", "replace_patch"] {
                    let p = root.join(format!("ui/{top}/chara/chara_{k}/chara_{k}_{ui}_{slot:02}.bntx"));
                    if p.is_file() { if let Ok(p) = self.vanilla.picture(&p, w) { return Some(p); } }
                }
            }
        }
        None
    }

    pub fn game_portrait(&self, fighter: &str, slot: u16, kinds: &[u8], w: u32) -> Option<PathBuf> {
        let f = self.fighter(fighter)?;
        let arc = self.arc();
        for k in kinds {
            for ui in f.ui {
                for top in ["replace", "replace_patch"] {
                    let p = format!("ui/{top}/chara/chara_{k}/chara_{k}_{ui}_{slot:02}.bntx");
                    if arc.as_ref().map_or(false, |a| !a.has(&p)) { continue; }
                    if let Some(p) = self.vanilla.get(&p) { if let Ok(p) = self.vanilla.picture(&p, w) { return Some(p); } }
                }
            }
        }
        None
    }

    /// The costume as a .glb. `root` None: the game's own.
    pub fn model(&self, root: Option<&Path>, fighter: &str, slot: u16) -> Result<PathBuf> {
        let f = self.fighter(fighter).ok_or(anyhow!("no such fighter"))?;
        let scan = root.map(crate::scan::scan).transpose()?;
        let folder = match &scan {
            Some(s) => *f.folders.iter().find(|x| s.files.iter().any(|y| y.path.starts_with(&format!("fighter/{x}/model/body/c{slot:02}/")))).unwrap_or(&f.folders[0]),
            None => {
                // (Pokémon Trainer stands behind the three that fight)
                let arc = self.arc();
                *f.folders.iter().find(|x| arc.as_ref().map_or(true, |a| a.has(&format!("fighter/{x}/model/body/c00/model.numshb")))).unwrap_or(&f.folders[0])
            }
        };
        let key = format!("{:x}_{folder}_{slot:02}", scan.as_ref().map_or(0, |s: &Scan| s.stamp ^ crate::hash::hash40(&s.folder.to_string_lossy())));
        let out = self.game.cache().join("models").join(format!("{key}.glb"));
        if out.is_file() { return Ok(out); }
        let base = if slot > 7 { 0 } else { slot };
        let find = |dir: &str, name: &str| -> Option<PathBuf> {
            let of = |c: u16| format!("fighter/{folder}/{dir}/c{c:02}/{name}");
            if let Some(r) = root { let p = r.join(of(slot)); if p.is_file() { return Some(p); } }
            self.vanilla.get(&of(base)).or_else(|| (base != 0).then(|| self.vanilla.get(&of(0))).flatten())
        };
        let d = model3d::build(&find)?;
        std::fs::create_dir_all(out.parent().unwrap())?;
        // (the last two hundred or so stay)
        if let Ok(r) = std::fs::read_dir(out.parent().unwrap()) {
            let mut v: Vec<_> = r.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
            if v.len() > 220 { v.sort(); for (_, p) in v.iter().take(60) { let _ = std::fs::remove_file(p); } }
        }
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, d)?;
        std::fs::rename(&tmp, &out)?;
        Ok(out)
    }

    /// An ordinary picture file as a small JPEG or PNG, kept in the cache.
    pub fn thumb(&self, file: &Path, w: u32) -> Result<PathBuf> {
        let m = std::fs::metadata(file)?;
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (file, m.len(), m.modified().ok(), w).hash(&mut h);
        let dir = self.game.cache().join("pictures");
        let base = dir.join(format!("{:016x}", h.finish()));
        for e in ["jpg", "png"] { let p = base.with_extension(e); if p.is_file() { return Ok(p); } }
        let mut r = image::ImageReader::open(file)?.with_guessed_format()?;
        let mut lim = image::Limits::default();
        lim.max_image_width = Some(12000);
        lim.max_image_height = Some(12000);
        lim.max_alloc = Some(600 << 20);
        r.limits(lim);
        let im = r.decode()?;
        let im = if im.width() > w { im.resize(w, u32::MAX, image::imageops::FilterType::CatmullRom) } else { im };
        std::fs::create_dir_all(&dir)?;
        let clear = im.color().has_alpha() && im.to_rgba8().pixels().any(|p| p[3] < 250);
        let out = base.with_extension(if clear { "png" } else { "jpg" });
        let tmp = base.with_extension(format!("{:?}.part", std::thread::current().id()).replace(['(', ')'], ""));
        if clear { im.save_with_format(&tmp, image::ImageFormat::Png)?; } else {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 88).encode_image(&im.to_rgb8())?;
        }
        std::fs::rename(&tmp, &out)?;
        Ok(out)
    }

    /// The best picture of what a mod does to a costume: its portrait, its own preview, or its test launch.
    pub fn mod_face(&self, name: &str, fighter: &str, slot: u16, kinds: &[u8], w: u32) -> Option<PathBuf> {
        let root = self.folder(name);
        self.mod_portrait(&root, None, fighter, slot, kinds, w)
            .or_else(|| { let s = self.look(name).ok()?; self.thumb(s.scan.previews.first()?, w).ok() })
            .or_else(|| { let shot = self.state.lock().mods.get(name)?.test.as_ref()?.shots.last()?.clone(); self.thumb(&self.game.locker().join("shots").join(shot), w).ok() })
            // (a skin for an added fighter without pictures: that fighter's own, not the one's it's built on)
            .or_else(|| { let n = self.added.lock().iter().find(|x| x.2.id == fighter && x.0 != name)?.0.clone(); self.mod_portrait(&self.folder(&n), None, fighter, slot, kinds, w) })
    }
}
