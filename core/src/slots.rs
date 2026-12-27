//! Where a path says which fighter and which costume slot it is for, and the same path for another slot.
use crate::roster;
use once_cell::sync::Lazy;
use regex::Regex;

#[derive(Clone, Debug, PartialEq)]
pub struct SlotRef {
    /// roster id
    pub fighter: String,
    pub slot: u16,
    /// The digits' place in the path.
    pub at: Vec<(usize, usize)>,
}

static FIGHTER: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(?:fighter|camera/fighter)/([^/]+)/(.*)$").unwrap());
static HAT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^fighter/kirby/(?:model|motion)/copy_([a-z]+)_").unwrap());
static CNN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(?:^|/)c(\d{2,3})(?:/|$)").unwrap());
static UI: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^ui/replace(?:_patch)?/chara/chara_\d+/chara_\d+_(.+)_(\d{2,3})\.bntx$").unwrap());
static SOUND: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^sound/bank/(?:fighter|fighter_voice)/(?:vc|se)_([a-z]+(?:_[a-z]+)*?)(?:_(?:cheer|ouen|win|final)[a-z0-9_]*)?_c(\d{2,3})(?:_[a-z0-9_]+)?\.").unwrap());
static EFFECT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^effect/fighter/([^/]+)/(.*)$").unwrap());
static EFFECT_C: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)_c(\d{2,3})(?:[./_]|$)").unwrap());

fn id_of(name: &str) -> String {
    let low = name.to_ascii_lowercase();
    roster::find(&low).map(|f| f.id.to_string()).unwrap_or(low)
}

/// The fighter a path is for, with its slot when it has one.
pub fn owner(path: &str) -> Option<(String, Option<SlotRef>)> {
    if let Some(m) = FIGHTER.captures(path) {
        let who = m.get(1).unwrap().as_str();
        if who.eq_ignore_ascii_case("common") {
            return None;
        }
        // (Kirby's hats go with the costume of the fighter he copies: fighter/luigi/kirbycopy/c01 loads copy_luigi_cap/c01)
        let id = match HAT.captures(path) {
            Some(h) => id_of(&h[1]),
            None => id_of(who),
        };
        let rest = m.get(2).unwrap();
        // (one c folder follows another only by sharing its slash: walked by hand)
        let mut at = vec![];
        let mut slot = None;
        let mut from = 0;
        while let Some(c) = CNN.captures_at(rest.as_str(), from) {
            let d = c.get(1).unwrap();
            let n: u16 = d.as_str().parse().unwrap_or(0);
            if slot.is_none() || slot == Some(n) {
                slot = Some(n);
                at.push((rest.start() + d.start(), rest.start() + d.end()));
            }
            from = d.end();
        }
        let r = slot.map(|slot| SlotRef { fighter: id.clone(), slot, at });
        return Some((id, r));
    }
    if let Some(m) = UI.captures(path) {
        let id = id_of(&m[1]);
        let d = m.get(2).unwrap();
        return Some((id.clone(), Some(SlotRef { fighter: id, slot: d.as_str().parse().ok()?, at: vec![(d.start(), d.end())] })));
    }
    if let Some(m) = SOUND.captures(path) {
        let id = id_of(&m[1]);
        let d = m.get(2).unwrap();
        return Some((id.clone(), Some(SlotRef { fighter: id, slot: d.as_str().parse().ok()?, at: vec![(d.start(), d.end())] })));
    }
    if let Some(m) = EFFECT.captures(path) {
        let id = id_of(m.get(1).unwrap().as_str());
        let rest = m.get(2).unwrap();
        let mut at = vec![];
        let mut slot = None;
        let mut from = 0;
        while let Some(c) = EFFECT_C.captures_at(rest.as_str(), from) {
            let d = c.get(1).unwrap();
            let n: u16 = d.as_str().parse().unwrap_or(0);
            if slot.is_none() || slot == Some(n) {
                slot = Some(n);
                at.push((rest.start() + d.start(), rest.start() + d.end()));
            }
            from = d.end();
        }
        let r = slot.map(|slot| SlotRef { fighter: id.clone(), slot, at });
        return Some((id, r));
    }
    static THEME: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^stream[:;]/sound/bgm/bgm_z\d+_f_([a-z_]+)\.").unwrap());
    if let Some(m) = THEME.captures(path) {
        return Some((id_of(&m[1]), None));
    }
    None
}

/// The path with its slot number changed.
pub fn with_slot(path: &str, r: &SlotRef, to: u16) -> String {
    let mut out = path.to_string();
    for &(a, b) in r.at.iter().rev() {
        out.replace_range(a..b, &format!("{to:02}"));
    }
    out
}

/// Why a skin made for one costume may not sit right on another: some fighters' costumes are different bodies.
pub fn unlike(fighter: &str, from: u16, to: u16) -> Option<&'static str> {
    if from == to || from > 7 || to > 7 { return None; }
    let odd = |a: u16| a % 2;
    const EACH: &str = "Every costume of this fighter is built differently, so a skin made for one can look wrong on another.";
    let group = |of: &dyn Fn(u16) -> u16, why| (of(from) != of(to)).then_some(why);
    match fighter {
        "link" | "wario" | "ike" | "ptrainer" | "wiifit" | "reflet" | "kamui" | "bayonetta" | "master" | "demon" | "packun" | "shizue" =>
            group(&odd, "This fighter's odd and even costumes are different models. Keep it on the same kind, or parts can look wrong."),
        "cloud" => group(&|c| if c % 2 == 0 { 0 } else if c < 5 { 1 } else { 2 }, "Cloud's costumes are three different outfits. This one is built on another."),
        "pickel" => group(&|c| if c % 2 == 0 { 0 } else if c < 7 { 1 } else { 2 }, "These costumes are different characters (Steve, Alex, the mobs), with different models."),
        "ice_climber" | "pikmin" => group(&|c| c / 4, "The first four and last four costumes swap who leads, so the models differ."),
        "jack" | "edge" => group(&|c| (c > 5) as u16, "The last two costumes are a different outfit with its own model."),
        "yoshi" | "shulk" => group(&|c| (c > 6) as u16, "The last costume is a different model from the rest."),
        "pacman" => group(&|c| (c > 0) as u16, "The first costume is a different model from the rest."),
        "brave" | "trail" => group(&|c| c % 4, "This fighter's costumes come in pairs four apart. Other places have a different model."),
        "pikachu" | "pichu" | "purin" | "murabito" | "koopajr" | "inkling" | "sonic" => Some(EACH),
        "mario" | "szerosuit" | "littlemac" | "metaknight" => group(&|c| (c > 5) as u16, "The last two costumes are a different outfit with its own model."),
        "ridley" => group(&|c| if c == 1 || c == 7 { c } else { 0 }, "Costumes c01 and c07 are a different model from the rest."),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mv(p: &str, to: u16) -> (String, u16, String) {
        let r = owner(p).unwrap().1.unwrap();
        (r.fighter.clone(), r.slot, with_slot(p, &r, to))
    }
    #[test]
    fn slots() {
        assert_eq!(mv("fighter/luigi/model/body/c01/model.numshb", 3), ("luigi".into(), 1, "fighter/luigi/model/body/c03/model.numshb".into()));
        assert_eq!(mv("fighter/nana/model/body/c07/def_nana_001_col.nutexb", 12).2, "fighter/nana/model/body/c12/def_nana_001_col.nutexb");
        assert_eq!(mv("fighter/sonic/c66/x/c66/y.bin", 8).2, "fighter/sonic/c08/x/c08/y.bin");
        assert_eq!(mv("fighter/sonic/c66", 8).2, "fighter/sonic/c08");
        assert_eq!(mv("fighter/sonic/c120/c120", 8).2, "fighter/sonic/c08/c08");
        assert_eq!(mv("ui/replace/chara/chara_1/chara_1_ice_climber_04.bntx", 9), ("ice_climber".into(), 4, "ui/replace/chara/chara_1/chara_1_ice_climber_09.bntx".into()));
        assert_eq!(mv("ui/replace_patch/chara/chara_4/chara_4_eflame_first_02.bntx", 0).0, "eflame");
        assert_eq!(mv("sound/bank/fighter_voice/vc_mario_cheer_c03.nus3audio", 5), ("mario".into(), 3, "sound/bank/fighter_voice/vc_mario_cheer_c05.nus3audio".into()));
        assert_eq!(mv("sound/bank/fighter/se_sonic_c67.tonelabel", 1).2, "sound/bank/fighter/se_sonic_c01.tonelabel");
        assert_eq!(mv("effect/fighter/cloud/ef_cloud_c02.eff", 6).2, "effect/fighter/cloud/ef_cloud_c06.eff");
        assert_eq!(mv("effect/fighter/cloud/trail_c02/a.nutexb", 6).2, "effect/fighter/cloud/trail_c06/a.nutexb");
        assert_eq!(mv("camera/fighter/luigi/c01/j02win1.nuanmb", 2).2, "camera/fighter/luigi/c02/j02win1.nuanmb");
        assert_eq!(mv("fighter/kirby/model/copy_luigi_cap/c01/model.numshb", 9), ("luigi".into(), 1, "fighter/kirby/model/copy_luigi_cap/c09/model.numshb".into()));
        assert_eq!(mv("fighter/kirby/model/body/c01/model.numshb", 2).0, "kirby");
        assert!(owner("fighter/luigi/param/vl.prc").unwrap().1.is_none());
        assert_eq!(owner("stream:/sound/bgm/bgm_z47_f_sonic.nus3audio").unwrap().0, "sonic");
        assert!(owner("ui/message/msg_name.msbt").is_none());
    }
}
