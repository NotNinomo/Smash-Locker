//! The game's settings files (.prc), read far enough to find a fighter's row in ui_chara_db.
use crate::hash::hash40;
use anyhow::{bail, Context, Result};

#[derive(Debug, Clone)]
pub enum P {
    Num(i64),
    Float(f32),
    Hash(u64),
    Text(String),
    List(Vec<P>),
    Struct(Vec<(u64, P)>),
}

struct R<'a> {
    d: &'a [u8],
    hashes: usize,
    refs: usize,
}

impl R<'_> {
    fn u32(&self, o: usize) -> Result<usize> {
        Ok(u32::from_le_bytes(self.d.get(o..o + 4).context("the file is cut short")?.try_into().unwrap()) as usize)
    }
    fn hash(&self, i: usize) -> Result<u64> {
        let o = self.hashes + i * 8;
        Ok(u64::from_le_bytes(self.d.get(o..o + 8).context("the file is cut short")?.try_into().unwrap()))
    }
    fn at(&self, o: usize, depth: usize) -> Result<P> {
        if depth > 40 {
            bail!("the file goes round in circles");
        }
        let b = |n: usize| self.d.get(o + 1..o + 1 + n).context("the file is cut short");
        Ok(match *self.d.get(o).context("the file is cut short")? {
            1 => P::Num((b(1)?[0] != 0) as i64),
            2 => P::Num(b(1)?[0] as i8 as i64),
            3 => P::Num(b(1)?[0] as i64),
            4 => P::Num(i16::from_le_bytes(b(2)?.try_into().unwrap()) as i64),
            5 => P::Num(u16::from_le_bytes(b(2)?.try_into().unwrap()) as i64),
            6 => P::Num(i32::from_le_bytes(b(4)?.try_into().unwrap()) as i64),
            7 => P::Num(u32::from_le_bytes(b(4)?.try_into().unwrap()) as i64),
            8 => P::Float(f32::from_le_bytes(b(4)?.try_into().unwrap())),
            9 => P::Hash(self.hash(self.u32(o + 1)?)?),
            10 => {
                let s = self.refs + self.u32(o + 1)?;
                let raw = self.d.get(s..).context("the file is cut short")?;
                P::Text(String::from_utf8_lossy(raw.split(|c| *c == 0).next().unwrap_or(&[])).to_string())
            }
            11 => {
                let n = self.u32(o + 1)?;
                if n > self.d.len() { bail!("the file is damaged"); }
                P::List((0..n).map(|i| self.at(o + self.u32(o + 5 + i * 4)?, depth + 1)).collect::<Result<_>>()?)
            }
            12 => {
                let (n, r) = (self.u32(o + 1)?, self.refs + self.u32(o + 5)?);
                if n > self.d.len() { bail!("the file is damaged"); }
                P::Struct((0..n).map(|i| Ok((self.hash(self.u32(r + i * 8)?)?, self.at(o + self.u32(r + i * 8 + 4)?, depth + 1)?))).collect::<Result<_>>()?)
            }
            t => bail!("the file has a value of unknown kind {t}"),
        })
    }
}

pub fn parse(d: &[u8]) -> Result<P> {
    if d.get(..8) != Some(b"paracobn") {
        bail!("not a .prc file");
    }
    let mut r = R { d, hashes: 0x10, refs: 0 };
    let (h, f) = (r.u32(8)?, r.u32(12)?);
    r.refs = 0x10 + h;
    r.at(0x10 + h + f, 0)
}

impl P {
    pub fn get(&self, name: &str) -> Option<&P> {
        let h = hash40(name);
        match self {
            P::Struct(v) => v.iter().find(|x| x.0 == h).map(|x| &x.1),
            _ => None,
        }
    }
    pub fn list(&self) -> &[P] {
        if let P::List(v) = self { v } else { &[] }
    }
    pub fn num(&self) -> Option<i64> {
        if let P::Num(n) = self { Some(*n) } else { None }
    }
    pub fn hash(&self) -> Option<u64> {
        if let P::Hash(h) = self { Some(*h) } else { None }
    }
}

/// (row, costumes) of a fighter in ui_chara_db, by its ui_chara_ name.
pub fn chara_row(db: &P, ui: &str) -> Option<(usize, i64)> {
    let id = hash40(&format!("ui_chara_{ui}"));
    db.get("db_root")?.list().iter().enumerate().find(|(_, e)| e.get("ui_chara_id").and_then(P::hash) == Some(id))
        .map(|(i, e)| (i, e.get("color_num").and_then(P::num).unwrap_or(8)))
}

/// A patch giving those rows that many costumes.
pub fn color_patch(rows: &[(usize, i64)]) -> String {
    let mut t = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<struct>\n  <list hash=\"db_root\">\n");
    for (i, n) in rows {
        t += &format!("    <struct index=\"{i}\">\n      <byte hash=\"color_num\">{n}</byte>\n    </struct>\n");
    }
    t + "  </list>\n</struct>\n"
}
