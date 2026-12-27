//! A costume as a .glb with its idle animation, for the 3D view: the mod's files, and the game's where it has none.
use crate::tex;
use anyhow::{anyhow, bail, Context, Result};
use rayon::prelude::*;
use serde_json::{json, Value};
use ssbh_data::{anim_data::{AnimData, GroupType, TrackValues}, matl_data::MatlData, mesh_data::{MeshData, VectorData}, modl_data::ModlData, skel_data::SkelData};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;

/// Finds a file of the costume: by its folder ("model/body", "motion/body") and name.
pub type Find<'a> = &'a (dyn Fn(&str, &str) -> Option<PathBuf> + Sync);

type M4 = [[f32; 4]; 4];
const ONE: M4 = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];

/// a then b (rows are where the axes go, as the game keeps them)
fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [[0.; 4]; 4];
    for i in 0..4 { for j in 0..4 { o[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum(); } }
    o
}

fn inverse(m: &M4) -> M4 {
    let a = |i: usize, j: usize| m[i][j];
    let c = |i: usize, j: usize| { let (p, q, r, s) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3); a(p, r) * a(q, s) - a(p, s) * a(q, r) };
    let det = a(0, 0) * c(0, 0) + a(0, 1) * c(0, 1) + a(0, 2) * c(0, 2);
    let d = if det.abs() < 1e-12 { 0. } else { 1. / det };
    let mut o = ONE;
    for i in 0..3 { for j in 0..3 { o[i][j] = c(j, i) * d; } }
    for j in 0..3 { o[3][j] = -(0..3).map(|k| a(3, k) * o[k][j]).sum::<f32>(); }
    o
}

fn point(m: &M4, p: [f32; 3], w: f32) -> [f32; 3] {
    let mut o = [0.; 3];
    for (j, x) in o.iter_mut().enumerate() { *x = p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + w * m[3][j]; }
    o
}

/// (translation, rotation xyzw, scale)
fn pieces(m: &M4) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let len = |r: usize| (m[r][0].powi(2) + m[r][1].powi(2) + m[r][2].powi(2)).sqrt().max(1e-9);
    let s = [len(0), len(1), len(2)];
    let r = |i: usize, j: usize| m[j][i] / s[j];
    let t = r(0, 0) + r(1, 1) + r(2, 2);
    let q = if t > 0. { let k = (t + 1.).sqrt() * 2.; [(r(2, 1) - r(1, 2)) / k, (r(0, 2) - r(2, 0)) / k, (r(1, 0) - r(0, 1)) / k, k / 4.] }
        else if r(0, 0) > r(1, 1) && r(0, 0) > r(2, 2) { let k = (1. + r(0, 0) - r(1, 1) - r(2, 2)).sqrt() * 2.; [k / 4., (r(0, 1) + r(1, 0)) / k, (r(0, 2) + r(2, 0)) / k, (r(2, 1) - r(1, 2)) / k] }
        else if r(1, 1) > r(2, 2) { let k = (1. + r(1, 1) - r(0, 0) - r(2, 2)).sqrt() * 2.; [(r(0, 1) + r(1, 0)) / k, k / 4., (r(1, 2) + r(2, 1)) / k, (r(0, 2) - r(2, 0)) / k] }
        else { let k = (1. + r(2, 2) - r(0, 0) - r(1, 1)).sqrt() * 2.; [(r(0, 2) + r(2, 0)) / k, (r(1, 2) + r(2, 1)) / k, k / 4., (r(1, 0) - r(0, 1)) / k] };
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    ([m[3][0], m[3][1], m[3][2]], q.map(|x| x / n), s)
}

fn v3(d: &VectorData) -> Vec<[f32; 3]> {
    match d {
        VectorData::Vector2(v) => v.iter().map(|p| [p[0], p[1], 0.]).collect(),
        VectorData::Vector3(v) => v.iter().map(|p| [p[0], p[1], p[2]]).collect(),
        VectorData::Vector4(v) => v.iter().map(|p| [p[0], p[1], p[2]]).collect(),
    }
}
fn v2(d: &VectorData) -> Vec<[f32; 2]> {
    v3(d).into_iter().map(|p| [p[0], p[1]]).collect()
}

#[derive(Default)]
struct Glb { bin: Vec<u8>, views: Vec<Value>, access: Vec<Value> }

impl Glb {
    fn view(&mut self, d: &[u8], target: Option<u32>) -> usize {
        while self.bin.len() % 4 != 0 { self.bin.push(0); }
        let mut v = json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": d.len()});
        if let Some(t) = target { v["target"] = json!(t); }
        self.bin.extend_from_slice(d);
        self.views.push(v);
        self.views.len() - 1
    }
    fn put<T: bytemuck::Pod>(&mut self, d: &[T], kind: &str, comp: u32, target: Option<u32>, bounds: Option<(Vec<f32>, Vec<f32>)>) -> usize {
        let v = self.view(bytemuck::cast_slice(d), target);
        let mut a = json!({"bufferView": v, "componentType": comp, "count": d.len(), "type": kind});
        if let Some((lo, hi)) = bounds { a["min"] = json!(lo); a["max"] = json!(hi); }
        self.access.push(a);
        self.access.len() - 1
    }
}

fn read<T>(p: Option<PathBuf>, what: &str, f: impl FnOnce(&mut Cursor<Vec<u8>>) -> Result<T, Box<dyn std::error::Error>> + std::panic::UnwindSafe) -> Result<T> {
    let d = std::fs::read(p.ok_or(anyhow!("it has no {what}"))?)?;
    match std::panic::catch_unwind(move || f(&mut Cursor::new(d))) { Ok(Ok(v)) => Ok(v), _ => bail!("its {what} is damaged") }
}

/// What a mesh is switched by: "openblink" of "Mario_FaceN_openblink_VIS_O_OBJShape".
fn vis(name: &str) -> String {
    name.split("_VIS").next().unwrap_or(name).to_lowercase()
}

pub fn build(find: Find) -> Result<Vec<u8>> {
    let mesh = read(find("model/body", "model.numshb"), "mesh", |c| Ok(MeshData::read(c)?))?;
    let modl = read(find("model/body", "model.numdlb"), "model list", |c| Ok(ModlData::read(c)?))?;
    let skel = read(find("model/body", "model.nusktb"), "skeleton", |c| Ok(SkelData::read(c)?))?;
    let matl = read(find("model/body", "model.numatb"), "materials", |c| Ok(MatlData::read(c)?)).ok();
    let anim = ["a00wait1.nuanmb", "a00wait2.nuanmb", "a00wait3.nuanmb"].iter().find_map(|n| read(find("motion/body", n), "animation", |c| Ok(AnimData::read(c)?)).ok());

    let mut g = Glb::default();
    // ---- bones
    let bones = &skel.bones;
    let mut world: Vec<Option<M4>> = vec![None; bones.len()];
    fn place(i: usize, b: &[ssbh_data::skel_data::BoneData], w: &mut Vec<Option<M4>>, depth: usize) -> M4 {
        if let Some(m) = w[i] { return m; }
        let m = match b[i].parent_index { Some(p) if p < b.len() && depth < 256 => { let pm = place(p, b, w, depth + 1); mul(&b[i].transform, &pm) } _ => b[i].transform };
        w[i] = Some(m);
        m
    }
    let world: Vec<M4> = (0..bones.len()).map(|i| place(i, bones, &mut world, 0)).collect();
    let index: HashMap<String, usize> = bones.iter().enumerate().map(|(i, b)| (b.name.to_lowercase(), i)).collect();
    let mut nodes: Vec<Value> = bones.iter().map(|b| { let (t, r, s) = pieces(&b.transform); json!({"name": b.name, "translation": t, "rotation": r, "scale": s}) }).collect();
    let mut roots = vec![];
    for (i, b) in bones.iter().enumerate() {
        match b.parent_index { Some(p) if p < bones.len() => { let n = &mut nodes[p]; if n["children"].is_null() { n["children"] = json!([]); } n["children"].as_array_mut().unwrap().push(json!(i)); } _ => roots.push(i) }
    }
    let ibm: Vec<M4> = world.iter().map(inverse).collect();
    let ibm = g.put(&ibm, "MAT4", 5126, None, None);

    // ---- which meshes show
    let mut shown: HashMap<String, bool> = HashMap::new();
    for gr in anim.iter().flat_map(|a| &a.groups).filter(|x| matches!(x.group_type, GroupType::Visibility)) {
        for n in &gr.nodes { if let Some(TrackValues::Boolean(v)) = n.tracks.first().map(|t| &t.values) { shown.insert(n.name.to_lowercase(), v.first().copied().unwrap_or(true)); } }
    }
    // (faces for other moods, when no animation says which one is on)
    let mood = |n: &str| ["blink", "half", "attack", "ouch", "talk", "capture", "ottotto", "escape", "harf", "hot", "result", "voice", "down", "fall", "bound", "heavy", "pattern", "smalleye", "bigeye", "appeal", "final", "catch", "mouth_open"].iter().any(|w| n.contains(w)) && !n.contains("openblink") && !n.contains("patterna");
    let label: HashMap<(&str, u64), &str> = modl.entries.iter().map(|e| ((e.mesh_object_name.as_str(), e.mesh_object_subindex), e.material_label.as_str())).collect();
    let mats: HashMap<&str, &ssbh_data::matl_data::MatlEntryData> = matl.iter().flat_map(|m| &m.entries).map(|e| (e.material_label.as_str(), e)).collect();

    // ---- meshes
    let mut prims: Vec<(Value, String)> = vec![];
    let mut used: Vec<String> = vec![];
    for o in &mesh.objects {
        let v = vis(&o.name);
        let on = shown.get(&v).copied().or_else(|| shown.iter().find(|(k, _)| v.ends_with(k.as_str())).map(|x| *x.1)).unwrap_or_else(|| !(o.name.contains("_VIS") && mood(&v)));
        if !on { continue; }
        let Some(mut pos) = o.positions.first().map(|a| v3(&a.data)) else { continue };
        if pos.is_empty() || o.vertex_indices.is_empty() || o.vertex_indices.iter().any(|i| *i as usize >= pos.len()) { continue; }
        let mut nor = o.normals.first().map(|a| v3(&a.data)).filter(|n| n.len() == pos.len());
        let uv = o.texture_coordinates.iter().find(|a| a.name == "map1").or(o.texture_coordinates.first()).map(|a| v2(&a.data)).filter(|n| n.len() == pos.len());
        let mut w: Vec<[(u16, f32); 4]> = vec![[(0, 0.); 4]; pos.len()];
        for b in &o.bone_influences {
            let Some(&i) = index.get(&b.bone_name.to_lowercase()) else { continue };
            for x in &b.vertex_weights {
                let Some(q) = w.get_mut(x.vertex_index as usize) else { continue };
                if let Some(least) = q.iter_mut().min_by(|a, b| a.1.total_cmp(&b.1)) { if x.vertex_weight > least.1 { *least = (i as u16, x.vertex_weight); } }
            }
        }
        if o.bone_influences.is_empty() {
            // (a rigid piece, kept in its bone's own space)
            let i = index.get(&o.parent_bone_name.to_lowercase()).copied();
            let m = i.map_or(ONE, |i| world[i]);
            for p in &mut pos { *p = point(&m, *p, 1.); }
            for n in nor.iter_mut().flatten() { *n = point(&m, *n, 0.); }
            for q in &mut w { q[0] = (i.unwrap_or(0) as u16, 1.); }
        }
        let joints: Vec<[u16; 4]> = w.iter().map(|q| q.map(|x| x.0)).collect();
        let weights: Vec<[f32; 4]> = w.iter().map(|q| { let s: f32 = q.iter().map(|x| x.1).sum(); if s > 0. { q.map(|x| x.1 / s) } else { [1., 0., 0., 0.] } }).collect();
        let (mut lo, mut hi) = (vec![f32::MAX; 3], vec![f32::MIN; 3]);
        for p in &pos { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
        let mut at = json!({"POSITION": g.put(&pos, "VEC3", 5126, Some(34962), Some((lo, hi))), "JOINTS_0": g.put(&joints, "VEC4", 5123, Some(34962), None), "WEIGHTS_0": g.put(&weights, "VEC4", 5126, Some(34962), None)});
        if let Some(n) = nor {
            let n: Vec<[f32; 3]> = n.iter().map(|v| { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); if l > 1e-6 { [v[0] / l, v[1] / l, v[2] / l] } else { [0., 1., 0.] } }).collect();
            at["NORMAL"] = json!(g.put(&n, "VEC3", 5126, Some(34962), None));
        }
        if let Some(t) = uv { at["TEXCOORD_0"] = json!(g.put(&t, "VEC2", 5126, Some(34962), None)); }
        let idx = g.put(&o.vertex_indices, "SCALAR", 5125, Some(34963), None);
        let m = label.get(&(o.name.as_str(), o.subindex)).copied().unwrap_or("").to_string();
        if !used.contains(&m) { used.push(m.clone()); }
        prims.push((json!({"attributes": at, "indices": idx}), m));
    }
    if prims.is_empty() { bail!("nothing of it shows"); }

    // ---- materials
    let slot = |m: &str, n: &str| mats.get(m).and_then(|e| e.textures.iter().find(|t| format!("{:?}", t.param_id) == n)).map(|t| t.data.to_lowercase()).filter(|t| !t.is_empty() && !t.starts_with('/') && !t.starts_with('#'));
    #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    enum Use { Col, Nor, Prm, Emi }
    let mut want: Vec<(String, Use)> = vec![];
    for m in &used { for (n, u) in [("Texture0", Use::Col), ("Texture4", Use::Nor), ("Texture6", Use::Prm), ("Texture5", Use::Emi), ("Texture10", Use::Col)] { if let Some(t) = slot(m, n) { if !want.contains(&(t.clone(), u)) { want.push((t, u)); } } } }
    let pics: BTreeMap<(String, Use), (Vec<u8>, &'static str, bool)> = want.par_iter().filter_map(|(n, u)| {
        let d = std::fs::read(find("model/body", &format!("{n}.nutexb"))?).ok()?;
        let mut im = tex::fit(tex::nutexb(&d).ok()?.rgba(if *u == Use::Col { 1024 } else { 512 }).ok()?, if *u == Use::Col { 1024 } else { 512 });
        let clear = *u == Use::Col && im.pixels().any(|p| p[3] < 250);
        match u {
            Use::Nor => for p in im.pixels_mut() { let (x, y) = (p[0] as f32 / 127.5 - 1., p[1] as f32 / 127.5 - 1.); p[2] = (((1. - x * x - y * y).max(0.).sqrt() + 1.) * 127.5) as u8; p[3] = 255; },
            // (the game: metal, rough, occlusion, specular; glTF: occlusion, rough, metal)
            Use::Prm => for p in im.pixels_mut() { *p = image::Rgba([p[2], p[1], p[0], 255]); },
            _ => {}
        }
        let mut out = Cursor::new(vec![]);
        if clear { im.write_to(&mut out, image::ImageFormat::Png).ok()?; } else { image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&image::DynamicImage::ImageRgba8(im).to_rgb8()).ok()?; }
        Some(((n.clone(), *u), (out.into_inner(), if clear { "image/png" } else { "image/jpeg" }, clear)))
    }).collect();
    let mut images = vec![];
    let mut at: HashMap<(String, Use), (usize, bool)> = HashMap::new();
    for (k, (d, mime, clear)) in &pics { let v = g.view(d, None); at.insert(k.clone(), (images.len(), *clear)); images.push(json!({"bufferView": v, "mimeType": mime})); }
    let textures: Vec<Value> = (0..images.len()).map(|i| json!({"source": i, "sampler": 0})).collect();
    let materials: Vec<Value> = used.iter().map(|m| {
        let get = |n: &str, u: Use| slot(m, n).and_then(|t| at.get(&(t, u)).copied());
        let shader = mats.get(m.as_str()).map(|e| e.shader_label.clone()).unwrap_or_default();
        let mut o = json!({"name": m, "doubleSided": true, "pbrMetallicRoughness": {"metallicFactor": 0.0, "roughnessFactor": 0.7}});
        if let Some((i, clear)) = get("Texture0", Use::Col).or(get("Texture10", Use::Col)) {
            o["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": i});
            if clear { if shader.ends_with("_sort") || shader.ends_with("_far") || shader.ends_with("_near") { o["alphaMode"] = json!("BLEND"); } else { o["alphaMode"] = json!("MASK"); o["alphaCutoff"] = json!(0.4); } }
        }
        if let Some((i, _)) = get("Texture4", Use::Nor) { o["normalTexture"] = json!({"index": i}); }
        if let Some((i, _)) = get("Texture6", Use::Prm) { o["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({"index": i}); o["pbrMetallicRoughness"]["metallicFactor"] = json!(1.0); o["pbrMetallicRoughness"]["roughnessFactor"] = json!(1.0); o["occlusionTexture"] = json!({"index": i}); }
        if let Some((i, _)) = get("Texture5", Use::Emi) { o["emissiveTexture"] = json!({"index": i}); o["emissiveFactor"] = json!([1.0, 1.0, 1.0]); }
        o
    }).collect();
    let prims: Vec<Value> = prims.into_iter().map(|(mut p, m)| { p["material"] = json!(used.iter().position(|u| *u == m).unwrap()); p }).collect();

    // ---- the idle animation
    let (mut samplers, mut channels) = (vec![], vec![]);
    let mut times: HashMap<usize, usize> = HashMap::new();
    let mut done: HashSet<usize> = HashSet::new();
    for gr in anim.iter().flat_map(|a| &a.groups).filter(|x| matches!(x.group_type, GroupType::Transform)) {
        for n in &gr.nodes {
            let Some(&i) = index.get(&n.name.to_lowercase()) else { continue };
            let Some(t) = n.tracks.first() else { continue };
            let TrackValues::Transform(v) = &t.values else { continue };
            if v.is_empty() || !done.insert(i) { continue; }
            let (rt, rq) = (!t.transform_flags.override_translation, !t.transform_flags.override_rotation);
            if rt { nodes[i]["translation"] = json!([v[0].translation.x, v[0].translation.y, v[0].translation.z]); }
            if rq { nodes[i]["rotation"] = json!([v[0].rotation.x, v[0].rotation.y, v[0].rotation.z, v[0].rotation.w]); }
            if v.len() < 2 { continue; }
            let time = *times.entry(v.len()).or_insert_with(|| { let s: Vec<f32> = (0..v.len()).map(|f| f as f32 / 60.).collect(); let end = *s.last().unwrap(); g.put(&s, "SCALAR", 5126, None, Some((vec![0.], vec![end]))) });
            let mut add = |out: usize, path: &str| { samplers.push(json!({"input": time, "output": out, "interpolation": "LINEAR"})); channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": i, "path": path}})); };
            if rq {
                let q: Vec<[f32; 4]> = v.iter().map(|x| [x.rotation.x, x.rotation.y, x.rotation.z, x.rotation.w]).collect();
                add(g.put(&q, "VEC4", 5126, None, None), "rotation");
            }
            let p: Vec<[f32; 3]> = v.iter().map(|x| [x.translation.x, x.translation.y, x.translation.z]).collect();
            if rt && p.iter().any(|x| (0..3).any(|k| (x[k] - p[0][k]).abs() > 1e-4)) { add(g.put(&p, "VEC3", 5126, None, None), "translation"); }
        }
    }

    let body = nodes.len();
    nodes.push(json!({"name": "body", "mesh": 0, "skin": 0}));
    let mut scene = roots.clone();
    scene.push(body);
    while g.bin.len() % 4 != 0 { g.bin.push(0); }
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "Smash Locker"}, "scene": 0, "scenes": [{"nodes": scene}], "nodes": nodes,
        "meshes": [{"primitives": prims}], "skins": [{"joints": (0..bones.len()).collect::<Vec<_>>(), "inverseBindMatrices": ibm}],
        "materials": materials, "samplers": [{"wrapS": 10497, "wrapT": 10497, "magFilter": 9729, "minFilter": 9987}],
        "accessors": g.access, "bufferViews": g.views, "buffers": [{"byteLength": g.bin.len()}],
    });
    if !images.is_empty() { doc["images"] = json!(images); doc["textures"] = json!(textures); }
    if !channels.is_empty() { doc["animations"] = json!([{"name": "idle", "samplers": samplers, "channels": channels}]); }
    let mut text = serde_json::to_vec(&doc).context("writing the model")?;
    while text.len() % 4 != 0 { text.push(b' '); }
    let mut out = Vec::with_capacity(28 + text.len() + g.bin.len());
    out.extend(b"glTF");
    for n in [2u32, (28 + text.len() + g.bin.len()) as u32, text.len() as u32, 0x4E4F534A] { out.extend(n.to_le_bytes()); }
    out.extend(&text);
    for n in [g.bin.len() as u32, 0x004E4942] { out.extend(n.to_le_bytes()); }
    out.extend(&g.bin);
    Ok(out)
}
