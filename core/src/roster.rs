use once_cell::sync::Lazy;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Clone, Debug)]
pub struct Fighter {
    pub id: &'static str,
    pub num: &'static str,
    pub name: &'static str,
    pub series: &'static str,
    /// The folders under fighter/ that share this fighter's costume slot (Ice Climbers: both climbers).
    pub folders: &'static [&'static str],
    /// The names its portraits go by. The first is the one shown.
    pub ui: &'static [&'static str],
}

macro_rules! f {
    ($num:literal $id:literal $name:literal $series:literal) => {
        Fighter { id: $id, num: $num, name: $name, series: $series, folders: &[$id], ui: &[$id] }
    };
    ($num:literal $id:literal $name:literal $series:literal [$($fo:literal),*] [$($u:literal),*]) => {
        Fighter { id: $id, num: $num, name: $name, series: $series, folders: &[$($fo),*], ui: &[$($u),*] }
    };
}

pub static ROSTER: &[Fighter] = &[
    f!("1" "mario" "Mario" "Super Mario"),
    f!("2" "donkey" "Donkey Kong" "Donkey Kong"),
    f!("3" "link" "Link" "Zelda"),
    f!("4" "samus" "Samus" "Metroid"),
    f!("4ε" "samusd" "Dark Samus" "Metroid"),
    f!("5" "yoshi" "Yoshi" "Yoshi"),
    f!("6" "kirby" "Kirby" "Kirby"),
    f!("7" "fox" "Fox" "Star Fox"),
    f!("8" "pikachu" "Pikachu" "Pokémon"),
    f!("9" "luigi" "Luigi" "Super Mario"),
    f!("10" "ness" "Ness" "EarthBound"),
    f!("11" "captain" "Captain Falcon" "F-Zero"),
    f!("12" "purin" "Jigglypuff" "Pokémon"),
    f!("13" "peach" "Peach" "Super Mario"),
    f!("13ε" "daisy" "Daisy" "Super Mario"),
    f!("14" "koopa" "Bowser" "Super Mario"),
    f!("15" "ice_climber" "Ice Climbers" "Ice Climber" ["popo", "nana"] ["ice_climber"]),
    f!("16" "sheik" "Sheik" "Zelda"),
    f!("17" "zelda" "Zelda" "Zelda"),
    f!("18" "mariod" "Dr. Mario" "Super Mario"),
    f!("19" "pichu" "Pichu" "Pokémon"),
    f!("20" "falco" "Falco" "Star Fox"),
    f!("21" "marth" "Marth" "Fire Emblem"),
    f!("21ε" "lucina" "Lucina" "Fire Emblem"),
    f!("22" "younglink" "Young Link" "Zelda"),
    f!("23" "ganon" "Ganondorf" "Zelda"),
    f!("24" "mewtwo" "Mewtwo" "Pokémon"),
    f!("25" "roy" "Roy" "Fire Emblem"),
    f!("25ε" "chrom" "Chrom" "Fire Emblem"),
    f!("26" "gamewatch" "Mr. Game & Watch" "Game & Watch"),
    f!("27" "metaknight" "Meta Knight" "Kirby"),
    f!("28" "pit" "Pit" "Kid Icarus"),
    f!("28ε" "pitb" "Dark Pit" "Kid Icarus"),
    f!("29" "szerosuit" "Zero Suit Samus" "Metroid"),
    f!("30" "wario" "Wario" "Wario"),
    f!("31" "snake" "Snake" "Metal Gear"),
    f!("32" "ike" "Ike" "Fire Emblem"),
    f!("33" "ptrainer" "Pokémon Trainer" "Pokémon" ["ptrainer", "pzenigame", "pfushigisou", "plizardon"] ["ptrainer", "pzenigame", "pfushigisou", "plizardon"]),
    f!("36" "diddy" "Diddy Kong" "Donkey Kong"),
    f!("37" "lucas" "Lucas" "EarthBound"),
    f!("38" "sonic" "Sonic" "Sonic"),
    f!("39" "dedede" "King Dedede" "Kirby"),
    f!("40" "pikmin" "Olimar" "Pikmin"),
    f!("41" "lucario" "Lucario" "Pokémon"),
    f!("42" "robot" "R.O.B." "R.O.B."),
    f!("43" "toonlink" "Toon Link" "Zelda"),
    f!("44" "wolf" "Wolf" "Star Fox"),
    f!("45" "murabito" "Villager" "Animal Crossing"),
    f!("46" "rockman" "Mega Man" "Mega Man"),
    f!("47" "wiifit" "Wii Fit Trainer" "Wii Fit"),
    f!("48" "rosetta" "Rosalina & Luma" "Super Mario"),
    f!("49" "littlemac" "Little Mac" "Punch-Out!!"),
    f!("50" "gekkouga" "Greninja" "Pokémon"),
    f!("51" "miifighter" "Mii Brawler" "Mii"),
    f!("52" "miiswordsman" "Mii Swordfighter" "Mii"),
    f!("53" "miigunner" "Mii Gunner" "Mii"),
    f!("54" "palutena" "Palutena" "Kid Icarus"),
    f!("55" "pacman" "Pac-Man" "Pac-Man"),
    f!("56" "reflet" "Robin" "Fire Emblem"),
    f!("57" "shulk" "Shulk" "Xenoblade"),
    f!("58" "koopajr" "Bowser Jr." "Super Mario"),
    f!("59" "duckhunt" "Duck Hunt" "Duck Hunt"),
    f!("60" "ryu" "Ryu" "Street Fighter"),
    f!("60ε" "ken" "Ken" "Street Fighter"),
    f!("61" "cloud" "Cloud" "Final Fantasy"),
    f!("62" "kamui" "Corrin" "Fire Emblem"),
    f!("63" "bayonetta" "Bayonetta" "Bayonetta"),
    f!("64" "inkling" "Inkling" "Splatoon"),
    f!("65" "ridley" "Ridley" "Metroid"),
    f!("66" "simon" "Simon" "Castlevania"),
    f!("66ε" "richter" "Richter" "Castlevania"),
    f!("67" "krool" "King K. Rool" "Donkey Kong"),
    f!("68" "shizue" "Isabelle" "Animal Crossing"),
    f!("69" "gaogaen" "Incineroar" "Pokémon"),
    f!("70" "packun" "Piranha Plant" "Super Mario"),
    f!("71" "jack" "Joker" "Persona"),
    f!("72" "brave" "Hero" "Dragon Quest"),
    f!("73" "buddy" "Banjo & Kazooie" "Banjo-Kazooie"),
    f!("74" "dolly" "Terry" "Fatal Fury"),
    f!("75" "master" "Byleth" "Fire Emblem"),
    f!("76" "tantan" "Min Min" "ARMS"),
    f!("77" "pickel" "Steve" "Minecraft"),
    f!("78" "edge" "Sephiroth" "Final Fantasy"),
    f!("79" "eflame" "Pyra & Mythra" "Xenoblade" ["eflame", "elight", "element"] ["eflame_first", "elight_first", "eflame_only", "elight_only", "eflame", "elight", "element"]),
    f!("81" "demon" "Kazuya" "Tekken"),
    f!("82" "trail" "Sora" "Kingdom Hearts"),
];

static BY_NAME: Lazy<HashMap<&'static str, &'static Fighter>> = Lazy::new(|| {
    let mut m = HashMap::new();
    for f in ROSTER {
        for n in f.ui.iter().chain(f.folders).chain([&f.id]) {
            m.insert(*n, f);
        }
    }
    m
});

/// The roster entry a folder or portrait name belongs to.
pub fn find(name: &str) -> Option<&'static Fighter> {
    BY_NAME.get(name).copied()
}

/// "c01", "c00-c03, c05".
pub fn slots_text(slots: &[u16]) -> String {
    let mut s: Vec<u16> = slots.to_vec();
    s.sort_unstable();
    s.dedup();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < s.len() {
        let a = s[i];
        while i + 1 < s.len() && s[i + 1] == s[i] + 1 {
            i += 1;
        }
        out.push(if a == s[i] { format!("c{a:02}") } else { format!("c{a:02}-c{:02}", s[i]) });
        i += 1;
    }
    out.join(", ")
}
