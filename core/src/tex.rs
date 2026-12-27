//! The game's pictures: .nutexb (model textures) and .bntx (menu art), read and turned into plain RGBA.
use anyhow::{bail, Context, Result};
use image::RgbaImage;
use image_dds::{ImageFormat as F, Surface};
use tegra_swizzle::{block_height_mip0, div_round_up, mip_block_height, BlockHeight};

#[derive(Debug, Clone)]
pub struct Tex {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub layers: u32,
    pub mips: u32,
    pub format: F,
    pub block_height: Option<BlockHeight>,
    pub data: Vec<u8>,
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("cut short")?.try_into().unwrap()))
}
fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("cut short")?.try_into().unwrap()))
}

fn nutexb_format(n: u32) -> Option<F> {
    Some(match n {
        0x0100 => F::R8Unorm,
        0x0400 => F::Rgba8Unorm,
        0x0405 => F::Rgba8UnormSrgb,
        0x0434 => F::Rgba32Float,
        0x0450 => F::Bgra8Unorm,
        0x0455 => F::Bgra8UnormSrgb,
        0x0480 => F::BC1RgbaUnorm,
        0x0485 => F::BC1RgbaUnormSrgb,
        0x0490 => F::BC2RgbaUnorm,
        0x0495 => F::BC2RgbaUnormSrgb,
        0x04a0 => F::BC3RgbaUnorm,
        0x04a5 => F::BC3RgbaUnormSrgb,
        0x0180 => F::BC4RUnorm,
        0x0185 => F::BC4RSnorm,
        0x0280 => F::BC5RgUnorm,
        0x0285 => F::BC5RgSnorm,
        0x04d7 => F::BC6hRgbUfloat,
        0x04d8 => F::BC6hRgbSfloat,
        0x04e0 => F::BC7RgbaUnorm,
        0x04e5 => F::BC7RgbaUnormSrgb,
        _ => return None,
    })
}

fn bntx_format(n: u32) -> Option<F> {
    let srgb = n & 0xFF == 6;
    Some(match n >> 8 {
        0x02 => F::R8Unorm,
        0x0B => if srgb { F::Rgba8UnormSrgb } else { F::Rgba8Unorm },
        0x0C => if srgb { F::Bgra8UnormSrgb } else { F::Bgra8Unorm },
        0x1A => if srgb { F::BC1RgbaUnormSrgb } else { F::BC1RgbaUnorm },
        0x1B => if srgb { F::BC2RgbaUnormSrgb } else { F::BC2RgbaUnorm },
        0x1C => if srgb { F::BC3RgbaUnormSrgb } else { F::BC3RgbaUnorm },
        0x1D => F::BC4RUnorm,
        0x1E => F::BC5RgUnorm,
        0x1F => F::BC6hRgbUfloat,
        0x20 => if srgb { F::BC7RgbaUnormSrgb } else { F::BC7RgbaUnorm },
        _ => return None,
    })
}

/// (block width, block height, bytes a block)
pub fn block(f: F) -> (u32, u32, u32) {
    match f {
        F::R8Unorm => (1, 1, 1),
        F::Rgba8Unorm | F::Rgba8UnormSrgb | F::Bgra8Unorm | F::Bgra8UnormSrgb => (1, 1, 4),
        F::Rgba32Float => (1, 1, 16),
        F::BC1RgbaUnorm | F::BC1RgbaUnormSrgb | F::BC4RUnorm | F::BC4RSnorm => (4, 4, 8),
        _ => (4, 4, 16),
    }
}

fn mip0_bytes(w: u32, h: u32, d: u32, f: F) -> usize {
    let (bw, bh, bpp) = block(f);
    (w.div_ceil(bw) as usize) * (h.div_ceil(bh) as usize) * (d.max(1) as usize) * bpp as usize
}

/// The footer and the picture's bytes; an error says what is wrong with the file.
pub fn nutexb(d: &[u8]) -> Result<Tex> {
    if d.len() < 0xB0 {
        bail!("too small to be a texture ({} bytes)", d.len());
    }
    let f = &d[d.len() - 0xB0..];
    if &f[0xB0 - 8..0xB0 - 4] != b" XET" {
        bail!("its end is missing, so the file was cut short or isn't a .nutexb");
    }
    if &f[0x40..0x44] != b" XNT" {
        bail!("its footer is damaged");
    }
    let name = f[0x44..0x84].split(|b| *b == 0).next().unwrap_or(&[]);
    let (width, height, depth) = (u32_at(f, 0x84)?, u32_at(f, 0x88)?, u32_at(f, 0x8C)?);
    let fmt = u32_at(f, 0x90)?;
    let (mips, layers, size) = (u32_at(f, 0x98)?, u32_at(f, 0xA0)?, u32_at(f, 0xA4)? as usize);
    let format = nutexb_format(fmt).with_context(|| format!("picture format 0x{fmt:x} isn't one the game uses"))?;
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        bail!("its size says {width}x{height}");
    }
    if mips == 0 || mips > 16 {
        bail!("it says it has {mips} mip levels");
    }
    let body = d.len().saturating_sub(0x70 + 0x40 * layers.max(1) as usize);
    let _ = size;
    if mip0_bytes(width, height, depth, format) > body {
        bail!("it holds {body} bytes, too few for a {width}x{height} texture");
    }
    Ok(Tex { name: String::from_utf8_lossy(name).to_string(), width, height, depth: depth.max(1), layers: layers.max(1), mips, format, block_height: None, data: d[..body].to_vec() })
}

pub fn bntx(d: &[u8]) -> Result<Tex> {
    if d.len() < 0x68 || &d[..4] != b"BNTX" {
        bail!("it isn't a .bntx picture");
    }
    let total = u32_at(d, 0x1C)? as usize;
    if total > d.len() {
        bail!("the file was cut short: {} of {total} bytes", d.len());
    }
    if &d[0x20..0x24] != b"NX  " {
        bail!("it isn't a Switch picture");
    }
    let list = u64_at(d, 0x28)? as usize;
    let b = u64_at(d, list)? as usize;
    if d.get(b..b + 4) != Some(b"BRTI") {
        bail!("its picture header is damaged");
    }
    let mips = u16::from_le_bytes(d[b + 0x16..b + 0x18].try_into().unwrap()) as u32;
    let fmt = u32_at(d, b + 0x1C)?;
    let (width, height, depth, layers) = (u32_at(d, b + 0x24)?, u32_at(d, b + 0x28)?, u32_at(d, b + 0x2C)?, u32_at(d, b + 0x30)?);
    let log2 = u32_at(d, b + 0x34)? & 7;
    let size = u32_at(d, b + 0x50)? as usize;
    let name_at = u64_at(d, b + 0x60)? as usize;
    let ptrs = u64_at(d, b + 0x70)? as usize;
    let at = u64_at(d, ptrs)? as usize;
    let format = bntx_format(fmt).with_context(|| format!("picture format 0x{fmt:x} isn't one the game uses"))?;
    let name = d.get(name_at..name_at + 2).and_then(|n| d.get(name_at + 2..name_at + 2 + u16::from_le_bytes([n[0], n[1]]) as usize)).unwrap_or(&[]);
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        bail!("its size says {width}x{height}");
    }
    let data = d.get(at..at + size).with_context(|| "the picture runs past the end of the file")?.to_vec();
    Ok(Tex { name: String::from_utf8_lossy(name).to_string(), width, height, depth: depth.max(1), layers: layers.max(1), mips: mips.max(1), format,
        block_height: BlockHeight::new(1 << log2), data })
}

pub fn parse(path: &str, d: &[u8]) -> Result<Tex> {
    if path.to_ascii_lowercase().ends_with(".bntx") { bntx(d) } else { nutexb(d) }
}

impl Tex {
    /// The biggest mip no wider or taller than `max` (0: full size), decoded.
    pub fn rgba(&self, max: u32) -> Result<RgbaImage> {
        let (bw, bh, bpp) = block(self.format);
        let bh0 = self.block_height.unwrap_or_else(|| block_height_mip0(div_round_up(self.height, bh)));
        let mut off = 0usize;
        let mut mip = 0;
        let (mut w, mut h) = (self.width, self.height);
        loop {
            let (wb, hb) = (w.div_ceil(bw), h.div_ceil(bh));
            let mbh = if self.depth > 1 { BlockHeight::One } else { mip_block_height(hb, bh0) };
            let last = mip + 1 >= self.mips;
            if max == 0 || (w <= max && h <= max) || last || self.depth > 1 {
                let raw = &self.data[off.min(self.data.len())..];
                let need = tegra_swizzle::swizzle::swizzled_mip_size(wb, hb, 1, mbh, bpp);
                let padded;
                let src = if raw.len() < need { padded = { let mut v = raw.to_vec(); v.resize(need, 0); v }; &padded[..] } else { &raw[..need] };
                let lin = tegra_swizzle::swizzle::deswizzle_block_linear(wb, hb, 1, src, mbh, bpp).context("unpacking the picture")?;
                let s = Surface { width: w, height: h, depth: 1, layers: 1, mipmaps: 1, image_format: self.format, data: lin };
                let out = s.decode_rgba8()?.into_image()?;
                return Ok(out);
            }
            off += tegra_swizzle::swizzle::swizzled_mip_size(wb, hb, 1, mbh, bpp);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            mip += 1;
        }
    }
}

/// `im` made to fit in `max` pixels a side.
pub fn fit(im: RgbaImage, max: u32) -> RgbaImage {
    if max == 0 || (im.width() <= max && im.height() <= max) {
        return im;
    }
    let k = max as f32 / im.width().max(im.height()) as f32;
    let (w, h) = ((im.width() as f32 * k).round().max(1.0) as u32, (im.height() as f32 * k).round().max(1.0) as u32);
    image::imageops::resize(&im, w, h, image::imageops::FilterType::Triangle)
}
