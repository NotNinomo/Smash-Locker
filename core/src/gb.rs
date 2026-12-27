//! GameBanana's public API, as its own site uses it.
use anyhow::{anyhow, bail, Result};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// (the tests bring a small server of their own)
static SITE: Lazy<String> = Lazy::new(|| std::env::var("LOCKER_GB").ok().filter(|_| cfg!(debug_assertions)).unwrap_or("https://gamebanana.com".into()));

pub fn is_ours(url: &str) -> bool {
    url.starts_with(&format!("{}/", *SITE))
}
pub const GAME: u32 = 6498;
const AGENT: &str = "SmashLocker/0.1";

static HTTP: Lazy<ureq::Agent> = Lazy::new(|| {
    let tls = native_tls::TlsConnector::new().expect("tls");
    ureq::AgentBuilder::new().tls_connector(std::sync::Arc::new(tls)).user_agent(AGENT).timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(40)).build()
});
static SEEN: Lazy<Mutex<HashMap<String, (Instant, Value)>>> = Lazy::new(Default::default);
static LAST: Lazy<Mutex<Option<Instant>>> = Lazy::new(Default::default);

pub fn http() -> &'static ureq::Agent {
    &HTTP
}

fn plain(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(404, _) => anyhow!("GameBanana doesn't have that page any more"),
        ureq::Error::Status(429, _) => anyhow!("GameBanana is asking for a short break. Try again in a minute"),
        ureq::Error::Status(c, _) => anyhow!("GameBanana answered with an error ({c})"),
        ureq::Error::Transport(_) => anyhow!("GameBanana can't be reached. Check the internet connection"),
    }
}

fn get(path: &str) -> Result<Value> {
    if let Some((t, v)) = SEEN.lock().get(path) {
        if t.elapsed() < Duration::from_secs(300) { return Ok(v.clone()); }
    }
    {
        // (a site someone else pays for: at most three requests a second)
        let mut l = LAST.lock();
        if let Some(t) = *l {
            let gap = Duration::from_millis(330);
            if t.elapsed() < gap { std::thread::sleep(gap - t.elapsed()); }
        }
        *l = Some(Instant::now());
    }
    let r = HTTP.get(&format!("{}/apiv11{path}", *SITE)).call().map_err(plain)?;
    let v: Value = r.into_json()?;
    if let Some(c) = v["_sErrorCode"].as_str() {
        bail!("GameBanana: {}", v["_sErrorMessage"].as_str().unwrap_or(c));
    }
    let mut seen = SEEN.lock();
    if seen.len() > 400 { seen.clear(); }
    seen.insert(path.into(), (Instant::now(), v.clone()));
    Ok(v)
}

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Image {
    pub small: String,
    pub medium: String,
    pub full: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    pub id: u64,
    pub name: String,
    pub url: String,
    pub author: String,
    pub images: Vec<Image>,
    pub category: String,
    pub root: String,
    pub likes: u64,
    pub views: u64,
    pub downloads: u64,
    pub added: u64,
    pub updated: u64,
    pub version: String,
    pub adult: bool,
    pub obsolete: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct File {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub date: u64,
    pub description: String,
    pub downloads: u64,
    pub url: String,
    pub md5: String,
    /// GameBanana's own virus scan passed.
    pub clean: bool,
    pub archived: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub mods: Vec<Card>,
    pub total: u64,
    pub last: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Detail {
    #[serde(flatten)]
    pub card: Card,
    pub text: String,
    pub files: Vec<File>,
    /// (name, link)
    pub needs: Vec<(String, String)>,
    pub ratings: Vec<String>,
}

fn s(v: &Value) -> String {
    match v { Value::String(t) => t.clone(), Value::Number(n) => n.to_string(), _ => String::new() }
}

fn images(v: &Value) -> Vec<Image> {
    v["_aPreviewMedia"]["_aImages"].as_array().into_iter().flatten().filter_map(|i| {
        let base = i["_sBaseUrl"].as_str()?;
        let of = |k: &str| i[k].as_str().map(|f| format!("{base}/{f}"));
        let full = of("_sFile")?;
        Some(Image { small: of("_sFile220").or(of("_sFile100")).unwrap_or(full.clone()), medium: of("_sFile530").unwrap_or(full.clone()), full })
    }).collect()
}

fn card(v: &Value) -> Card {
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    Card {
        id: n("_idRow"), name: s(&v["_sName"]), url: s(&v["_sProfileUrl"]), author: s(&v["_aSubmitter"]["_sName"]), images: images(v),
        category: Some(s(&v["_aSubCategory"]["_sName"])).filter(|t| !t.is_empty()).unwrap_or(s(&v["_aCategory"]["_sName"])),
        root: Some(s(&v["_aRootCategory"]["_sName"])).filter(|t| !t.is_empty()).unwrap_or(s(&v["_aSuperCategory"]["_sName"])),
        likes: n("_nLikeCount"), views: n("_nViewCount"), downloads: n("_nDownloadCount"), added: n("_tsDateAdded"),
        updated: n("_tsDateUpdated").max(n("_tsDateModified").min(n("_tsDateUpdated"))).max(if n("_tsDateUpdated") == 0 { n("_tsDateAdded") } else { 0 }),
        version: s(&v["_sVersion"]), adult: v["_bHasContentRatings"].as_bool().unwrap_or(false) || v["_aContentRatings"].as_object().map_or(false, |o| !o.is_empty()),
        obsolete: v["_bIsObsolete"].as_bool().unwrap_or(false),
    }
}

fn file(v: &Value) -> File {
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    let scan = |k: &str, good: &str| v[k].as_str().map_or(true, |t| t.is_empty() || t == good);
    File {
        id: n("_idRow"), name: s(&v["_sFile"]), size: n("_nFilesize"), date: n("_tsDateAdded"), description: s(&v["_sDescription"]), downloads: n("_nDownloadCount"),
        url: s(&v["_sDownloadUrl"]), md5: s(&v["_sMd5Checksum"]).to_lowercase(), clean: scan("_sAvResult", "clean"), archived: v["_bIsArchived"].as_bool().unwrap_or(false),
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub text: String,
    pub category: Option<u32>,
    /// "downloads" | "likes" | "new" | "updated"
    pub sort: String,
    pub page: u32,
    pub adult: bool,
}

pub fn browse(q: &Query) -> Result<Page> {
    let page = q.page.max(1);
    let text = q.text.trim();
    // (the site's own search ranks best, and can't be narrowed to a category)
    let v = if text.chars().count() >= 3 && q.category.is_none() && q.sort.is_empty() {
        get(&format!("/Util/Search/Results?_sModelName=Mod&_idGameRow={GAME}&_sSearchString={}&_sOrder=best_match&_nPage={page}", enc(text)))?
    } else {
        let sort = match q.sort.as_str() { "likes" => "Generic_MostLiked", "new" => "Generic_Newest", "updated" => "Generic_LatestUpdated", _ => "Generic_MostDownloaded" };
        let mut u = format!("/Mod/Index?_nPerpage=30&_nPage={page}&_aFilters%5BGeneric_Game%5D={GAME}&_sSort={sort}");
        if let Some(c) = q.category { u = u.replace(&format!("_aFilters%5BGeneric_Game%5D={GAME}&"), "") + &format!("&_aFilters%5BGeneric_Category%5D={c}"); }
        if !text.is_empty() { u += &format!("&_aFilters%5BGeneric_Name%5D=contains%2C{}", enc(text)); }
        if !q.adult { u += "&_aFilters%5BGeneric_ContentRatings%5D=-"; }
        get(&u)?
    };
    let mut mods: Vec<Card> = v["_aRecords"].as_array().into_iter().flatten().map(card).collect();
    if !q.adult { mods.retain(|m| !m.adult); }
    Ok(Page { mods, total: v["_aMetadata"]["_nRecordCount"].as_u64().unwrap_or(0), last: v["_aMetadata"]["_bIsComplete"].as_bool().unwrap_or(false) })
}

pub fn detail(id: u64) -> Result<Detail> {
    let v = get(&format!("/Mod/{id}/ProfilePage"))?;
    let mut files: Vec<File> = v["_aFiles"].as_array().into_iter().flatten().map(file).collect();
    files.extend(v["_aArchivedFiles"].as_array().into_iter().flatten().map(|x| File { archived: true, ..file(x) }));
    let needs = v["_aRequirements"].as_array().into_iter().flatten().filter_map(|r| {
        let a = r.as_array()?;
        Some((a.first()?.as_str()?.to_string(), a.get(1).and_then(|x| x.as_str()).unwrap_or("").to_string()))
    }).collect();
    Ok(Detail { card: card(&v), text: words(&s(&v["_sText"])), files, needs, ratings: v["_aContentRatings"].as_object().into_iter().flatten().map(|(_, t)| s(t)).collect() })
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: u64,
    pub name: String,
    pub count: u64,
    /// The fighter it is for, by our id.
    pub fighter: Option<String>,
}

/// The game's categories, or the ones inside `of`.
pub fn categories(of: Option<u32>) -> Result<Vec<Category>> {
    let v = get(&match of { Some(c) => format!("/Mod/Categories?_idCategoryRow={c}&_sSort=a_to_z&_bShowEmpty=true"), None => format!("/Mod/Categories?_idGameRow={GAME}&_sSort=a_to_z&_bShowEmpty=true") })?;
    let plain = |t: &str| t.to_lowercase().replace('\u{e9}', "e").chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    Ok(v.as_array().into_iter().flatten().filter_map(|c| {
        let name = s(&c["_sName"]);
        let fighter = crate::roster::ROSTER.iter().find(|f| of.is_some() && plain(f.name) == plain(&name)).map(|f| f.id.to_string());
        Some(Category { id: c["_idRow"].as_u64()?, count: c["_nItemCount"].as_u64().unwrap_or(0), name, fighter })
    }).collect())
}

/// A page's text without its markup.
fn words(html: &str) -> String {
    static BREAK: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"(?i)<br\s*/?>|</(p|div|h\d|ul|ol|tr|blockquote)>").unwrap());
    static ITEM: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"(?i)<li[^>]*>").unwrap());
    static DROP: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"(?is)<(script|style|iframe)[^>]*>.*?</(script|style|iframe)>|<[^>]*>").unwrap());
    static MANY: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"[ \t\u{a0}]*\n(\s*\n)+").unwrap());
    let t = ITEM.replace_all(html, "\n\u{2022} ");
    let t = BREAK.replace_all(&t, "\n");
    let t = DROP.replace_all(&t, "");
    let t = t.replace("&nbsp;", " ").replace("&quot;", "\"").replace("&#039;", "'").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    MANY.replace_all(&t, "\n\n").trim().to_string()
}

/// The paths in an archive, before downloading it.
pub fn paths(file_id: u64) -> Result<Vec<String>> {
    let r = HTTP.get(&format!("{}/apiv11/File/{file_id}/RawFileList", *SITE)).call().map_err(plain)?;
    Ok(r.into_string()?.lines().map(|l| l.trim().replace('\\', "/")).filter(|l| !l.is_empty()).collect())
}

/// The files each of these mods offers now. One that was taken down is left out.
pub fn files_of(ids: &[u64]) -> Result<HashMap<u64, Vec<File>>> {
    let mut out = HashMap::new();
    for lot in ids.chunks(40) {
        let mut lot = lot.to_vec();
        while !lot.is_empty() {
            let list = lot.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let u = format!("/Mod/Multi?_csvRowIds={list}&_csvProperties=_idRow,_sName,_bIsTrashed,_bIsWithheld,_aFiles");
            match get(&u) {
                Ok(v) => {
                    for m in v.as_array().into_iter().flatten() {
                        if let Some(id) = m["_idRow"].as_u64() {
                            out.insert(id, m["_aFiles"].as_array().into_iter().flatten().map(file).collect());
                        }
                    }
                    break;
                }
                // (one missing mod fails the lot)
                Err(e) => {
                    let t = e.to_string();
                    let gone = lot.iter().copied().find(|i| t.contains(&format!("Mod.{i}")));
                    match gone { Some(g) => lot.retain(|i| *i != g), None => return Err(e) }
                }
            }
        }
    }
    Ok(out)
}

/// The mod id in a GameBanana link or a bare number, and the file's when it names one.
pub fn link(text: &str) -> Option<(u64, Option<u64>)> {
    static RX: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"(?i)gamebanana\.com/(?:mods|wips)/(?:download/)?(\d+)(?:[^\s]*?#FileInfo_(\d+))?").unwrap());
    let c = RX.captures(text)?;
    Some((c[1].parse().ok()?, c.get(2).and_then(|m| m.as_str().parse().ok())))
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_text() {
        assert_eq!(super::words("<p>Hi &amp; bye</p><br><br><ul><li>One</li><li><b>Two</b></li></ul><script>x()</script>"), "Hi & bye\n\n\u{2022} One\n\u{2022} Two");
    }

    #[test]
    fn links() {
        assert_eq!(super::link("https://gamebanana.com/mods/418557"), Some((418557, None)));
        assert_eq!(super::link("see https://gamebanana.com/mods/download/418557#FileInfo_910449 ok"), Some((418557, Some(910449))));
        assert_eq!(super::link("https://example.com/mods/1"), None);
    }
}
