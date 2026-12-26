//! M5's app registry, read into the Store's catalog on the device. The
//! rules are os/store/mirror.py's, which built the catalog in CI: the same
//! entries are listed or left out, and the text reads the same. M5's
//! registry is untrusted input. Every URL must be HTTPS on M5's hosts, and
//! every text field is cleaned and capped.

use crate::json::{self, Value};
use crate::store::{About, App, Flags, is_package, is_sha256};
use std::collections::HashMap;

pub const REGISTRY: &str = "https://raw.githubusercontent.com/CardputerZero/CardputerZero.github.io/main/generated/registry.json";
/// M5's copy in China: the same apps, each deb, icon and screenshot on
/// their mirror there.
pub const CN_REGISTRY: &str =
    "https://cardputer-zero-repo.oss-cn-shenzhen.aliyuncs.com/packages/cn/registry.json";
/// Where each kind of URL may point.
pub const DEB_HOSTS: &[&str] = &["https://github.com/CardputerZero/packages/releases/download/"];
pub const CN_HOSTS: &[&str] = &[CN_ROOT];
pub const ART_HOSTS: &[&str] = &["https://raw.githubusercontent.com/CardputerZero/"];
/// The folder M5 keeps icons and screenshots in, on GitHub and in China.
const ART_ROOT: &str = "https://raw.githubusercontent.com/CardputerZero/packages/main/";
const CN_ROOT: &str = "https://cardputer-zero-repo.oss-cn-shenzhen.aliyuncs.com/packages/";

/// The registry format this build reads.
const SCHEMA: i64 = 2;
pub const MAX_SHOTS: usize = 6;
const TITLE_CAP: usize = 40;
const SUMMARY_CAP: usize = 120;
const AUTHOR_CAP: usize = 40;
const LICENCE_CAP: usize = 40;
const CATEGORY_CAP: usize = 30;
const DESCRIPTION_CAP: usize = 2000;
/// Longer than any name M5 writes; a junk entry's name is cut to this.
const DROPPED_NAME_CAP: usize = 60;

/// Where one registry's URLs may point, and the words for a deb elsewhere.
struct Hosts {
    deb: &'static [&'static str],
    art: &'static [&'static str],
    elsewhere: &'static str,
}

const GITHUB: Hosts = Hosts {
    deb: DEB_HOSTS,
    art: ART_HOSTS,
    elsewhere: "deb URL not on M5's GitHub release",
};
const CHINA: Hosts = Hosts {
    deb: CN_HOSTS,
    art: CN_HOSTS,
    elsewhere: "deb URL not on M5's China mirror",
};

/// What the registry lists, as the Store reads it.
#[derive(Debug, Default)]
pub struct Listing {
    /// By package name.
    pub apps: Vec<App>,
    /// Each app's page, in the order of `apps`.
    pub about: Vec<About>,
    /// Package and icon URL, for the apps that have a usable one.
    pub icons: Vec<(String, String)>,
    /// Package and why it is left out, by package name.
    pub dropped: Vec<(String, String)>,
}

impl Listing {
    /// The `about` file's text.
    pub fn about_text(&self) -> String {
        self.apps
            .iter()
            .zip(&self.about)
            .map(|(a, ab)| ab.line(&a.package))
            .collect()
    }
}

/// Reads M5's registry, and its China copy for the deb URLs there. A
/// registry this build can't read is an error; a bad China copy only
/// leaves those URLs out.
pub fn read(registry: &[u8], cn: Option<&[u8]>) -> Result<Listing, String> {
    let cn_reg = cn.and_then(json::parse);
    let cn = cn_reg.as_ref().map(cn_downloads).unwrap_or_default();
    listing(registry, &GITHUB, &cn)
}

/// Reads the China copy alone, for a device that can't reach GitHub. Every
/// URL is China's, the deb's `url` too.
pub fn read_cn(registry: &[u8]) -> Result<Listing, String> {
    let mut l = listing(registry, &CHINA, &HashMap::new())?;
    for a in &mut l.apps {
        a.cn_url = a.url.clone();
    }
    Ok(l)
}

/// An icon's URL as GitHub has it, to name what is cached from it: the
/// same icon from China needs no second download.
pub fn art_key(url: &str) -> String {
    match url.strip_prefix(CN_ROOT) {
        Some(rest) => format!("{ART_ROOT}{rest}"),
        None => url.to_string(),
    }
}

fn listing(
    registry: &[u8],
    hosts: &Hosts,
    cn: &HashMap<String, &Value>,
) -> Result<Listing, String> {
    let reg = json::parse(registry).ok_or("M5's app list isn't valid JSON")?;
    if reg.get("schema_version").and_then(Value::as_int) != Some(SCHEMA) {
        return Err("M5's app list is in a format this version can't read".into());
    }
    let apps: Vec<&Value> = reg
        .get("apps")
        .map_or(&[][..], Value::as_arr)
        .iter()
        .filter(|a| a.is_obj())
        .collect();
    let mut dropped = screen(&apps, hosts);
    let mut out = Listing::default();
    let mut kept = Vec::new();
    for a in &apps {
        let pkg = download(a).and_then(|d| d.str("package")).unwrap_or("?");
        if usable(a, hosts).is_some() || dropped.contains_key(pkg) {
            continue;
        }
        match app(a, cn.get(pkg).copied()) {
            Ok(app) => kept.push((app, *a)),
            Err(why) => {
                dropped.insert(pkg.to_string(), why);
            }
        }
    }
    kept.sort_by(|x, y| x.0.package.cmp(&y.0.package));
    for (app, a) in kept {
        if let Some(u) = a.str("icon").filter(|u| url_ok(u, hosts.art)) {
            out.icons.push((app.package.clone(), u.to_string()));
        }
        out.about.push(about(a, hosts));
        out.apps.push(app);
    }
    out.dropped = dropped.into_iter().collect();
    out.dropped.sort();
    Ok(out)
}

fn download(a: &Value) -> Option<&Value> {
    a.get("download").filter(|d| d.is_obj())
}

/// The China copy's downloads by package. The last of a name wins.
fn cn_downloads(v: &Value) -> HashMap<String, &Value> {
    let mut out = HashMap::new();
    for a in v.get("apps").map_or(&[][..], Value::as_arr) {
        if let Some(d) = download(a)
            && let Some(p) = d.str("package")
        {
            out.insert(p.to_string(), d);
        }
    }
    out
}

/// Whether an entry is well formed enough to look at: why not, or None.
fn usable(a: &Value, hosts: &Hosts) -> Option<&'static str> {
    let Some(d) = download(a) else {
        return Some("no download");
    };
    if !d.str("package").is_some_and(is_package) {
        return Some("bad package name");
    }
    if !d.str("sha256").is_some_and(is_sha256) {
        return Some("no SHA-256");
    }
    if !d
        .get("size")
        .and_then(Value::as_int)
        .is_some_and(|s| 0 < s && s < 1 << 31)
    {
        return Some("bad size");
    }
    if !d.str("url").is_some_and(|u| url_ok(u, hosts.deb)) {
        return Some(hosts.elsewhere);
    }
    None
}

/// What is wrong before any app is built: package and why. A name listed
/// twice goes in both places, since neither can be trusted to be it.
fn screen(apps: &[&Value], hosts: &Hosts) -> HashMap<String, String> {
    let mut dropped = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for a in apps {
        let pkg = download(a).and_then(|d| d.str("package")).unwrap_or("?");
        if let Some(why) = usable(a, hosts) {
            let short: String = pkg.chars().take(DROPPED_NAME_CAP).collect();
            dropped.insert(short, why.to_string());
        } else if !seen.insert(pkg) {
            dropped.insert(pkg.to_string(), "listed twice".to_string());
        }
    }
    dropped
}

/// One usable entry as a catalog app, or why it is left out.
fn app(a: &Value, cn: Option<&Value>) -> Result<App, String> {
    let Some(d) = download(a) else {
        return Err("no download".into());
    };
    let s = |k: &str| d.str(k).unwrap_or("").to_string();
    let (pkg, sha256, url) = (s("package"), s("sha256"), s("url"));
    if d.str("type") != Some("deb") {
        return Err("not a deb".into());
    }
    // `name_version_arch.deb`, as dpkg names it.
    let arch = url
        .rsplit('/')
        .next()
        .and_then(|f| f.strip_suffix(".deb"))
        .and_then(|f| f.rsplit_once('_'))
        .map(|(_, a)| a);
    match arch {
        Some("arm64" | "all") => {}
        Some(a) => return Err(format!("architecture {a}")),
        None => return Err("no architecture in the deb's name".into()),
    }
    let version = a.str("version").unwrap_or("");
    if !version_ok(version) {
        return Err("bad version".into());
    }
    let perms = a.get("permissions");
    let perm = |k: &str| perms.and_then(|p| p.get(k));
    let mut flags = Flags(0);
    if perm("background_service").is_some_and(Value::truthy) {
        flags.0 |= Flags::SERVICE.0;
    }
    for (k, f) in [
        ("network", Flags::NETWORK),
        ("camera", Flags::CAMERA),
        ("microphone", Flags::MICROPHONE),
        ("additional_hardware", Flags::HARDWARE),
        ("external_display", Flags::DISPLAY),
        ("imu", Flags::IMU),
    ] {
        if perm(k) == Some(&Value::Bool(true)) {
            flags.0 |= f.0;
        }
    }
    let category = match a.get("categories") {
        Some(c) if c.truthy() => c.as_arr().first().map(text).unwrap_or_default(),
        _ => "Other".into(),
    };
    let author = match a.get("author") {
        Some(au) if au.is_obj() => au.get("display_name").map(text).unwrap_or_default(),
        au => au.map(text).unwrap_or_default(),
    };
    let share = a.get("share_code").map(text).unwrap_or_default();
    let cn_url = cn
        .filter(|c| c.str("sha256") == Some(sha256.as_str()))
        .and_then(|c| c.str("url"))
        .filter(|u| url_ok(u, CN_HOSTS))
        .unwrap_or("");
    let title = english(a, "title");
    Ok(App {
        version: version.to_string(),
        size: d.get("size").and_then(Value::as_int).unwrap_or(0) as u64,
        category: clean(&category, CATEGORY_CAP),
        flags,
        title: clean(if title.is_empty() { &pkg } else { &title }, TITLE_CAP),
        summary: clean(&english(a, "summary"), SUMMARY_CAP),
        author: clean(&author, AUTHOR_CAP),
        licence: clean(&a.get("license").map(text).unwrap_or_default(), LICENCE_CAP),
        cn_url: cn_url.to_string(),
        share: if share_ok(&share) {
            share
        } else {
            String::new()
        },
        desktop: String::new(),
        package: pkg,
        sha256,
        url,
    })
}

/// The description and up to six screenshots, unpinned: M5 gives no hash
/// for them.
fn about(a: &Value, hosts: &Hosts) -> About {
    let shots = a
        .get("screenshots")
        .map_or(&[][..], Value::as_arr)
        .iter()
        .take(MAX_SHOTS)
        .filter_map(Value::as_str)
        .filter(|u| url_ok(u, hosts.art))
        .map(|u| (crate::store::UNPINNED.to_string(), u.to_string()))
        .collect();
    About {
        description: plain(&english(a, "description")).replace("\\n", "\n"),
        shots,
    }
}

/// A value as Python's `str` gives it, for the types M5 writes.
fn text(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Num(n) => n.clone(),
        _ => String::new(),
    }
}

/// `^[0-9][A-Za-z0-9.+~:-]{0,99}$`
fn version_ok(s: &str) -> bool {
    s.len() <= 100 && crate::store::is_version(s)
}

/// `^[A-Z0-9]{1,8}$`
fn share_ok(s: &str) -> bool {
    (1..=8).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// HTTPS, URL characters only, under one of `hosts`.
pub fn url_ok(url: &str, hosts: &[&str]) -> bool {
    url.len() > "https://".len()
        && url.starts_with("https://")
        && url
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~:/?#@!$&'()*+,;=%-".contains(&b))
        && hosts.iter().any(|h| url.starts_with(h))
}

fn is_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{ff00}'..='\u{ffef}')
    })
}

/// A field in English: the top level unless it is CJK, then M5's `en`
/// locale when it has one. The device has no CJK font.
fn english(a: &Value, key: &str) -> String {
    let top = a.get(key).map(text).unwrap_or_default();
    if !is_cjk(&top) {
        return top;
    }
    for src in ["locales", "i18n"] {
        for lang in ["en", "en-US"] {
            if let Some(v) = a
                .get(src)
                .and_then(|s| s.get(lang))
                .and_then(|l| l.str(key))
                && !v.is_empty()
                && !is_cjk(v)
            {
                return v.to_string();
            }
        }
    }
    top
}

/// One field: no control characters, no tab or newline, space runs as
/// one, capped at `cap` characters.
pub fn clean(s: &str, cap: usize) -> String {
    let words: Vec<&str> = s
        .split(|c: char| {
            (c as u32) < 32
                || c as u32 == 127
                || matches!(c, '\u{2028}' | '\u{2029}' | '\u{85}')
                || c.is_whitespace()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let s = words.join(" ");
    if s.chars().count() <= cap {
        return s;
    }
    let cut: String = s.chars().take(cap.saturating_sub(1)).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// M5's descriptions carry some markdown. Plain text, paragraphs joined by
/// a backslash-n, as the about file holds them.
pub fn plain(md: &str) -> String {
    let s = md.replace("\r\n", "\n").replace('\r', "\n");
    let s = links(&s, true);
    let s = links(&s, false);
    let s: Vec<String> = s.split('\n').map(|l| bullet(heading(l))).collect();
    let s = s
        .join("\n")
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    // A literal backslash-n would read as a new paragraph on the device.
    let s = s.replace("\\n", "n");
    let mut paras = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    for line in s.split('\n') {
        if line.chars().all(char::is_whitespace) {
            paras.push(para.join("\n"));
            para.clear();
        } else {
            para.push(line);
        }
    }
    paras.push(para.join("\n"));
    let out: Vec<String> = paras
        .iter()
        .map(|p| clean(p, DESCRIPTION_CAP))
        .filter(|p| !p.is_empty())
        .collect();
    let out = out.join("\\n");
    if out.chars().count() <= DESCRIPTION_CAP {
        return out;
    }
    let cut: String = out.chars().take(DESCRIPTION_CAP - 1).collect();
    format!("{}\u{2026}", cut.trim_end_matches(['\\', ' ']))
}

/// `![alt](url)` goes, or with `image` false, `[text](url)` keeps its text.
fn links(s: &str, image: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let open = if image { "![" } else { "[" };
    while let Some(at) = rest.find(open) {
        let after = &rest[at + open.len()..];
        let link = after.find(']').and_then(|close| {
            let tail = after[close + 1..].strip_prefix('(')?;
            let end = tail.find(')')?;
            let used = open.len() + close + 1 + 1 + end + 1;
            Some((&after[..close], used))
        });
        match link {
            Some((label, used)) => {
                out.push_str(&rest[..at]);
                if !image {
                    out.push_str(label);
                }
                rest = &rest[at + used..];
            }
            None => {
                out.push_str(&rest[..at + open.len()]);
                rest = &rest[at + open.len()..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `^[ \t]{0,3}#{1,6}[ \t]*` goes.
fn heading(line: &str) -> &str {
    let ws = line.len() - line.trim_start_matches([' ', '\t']).len();
    if ws > 3 {
        return line;
    }
    let after = &line[ws..];
    let hashes = after.len() - after.trim_start_matches('#').len();
    if hashes == 0 {
        return line;
    }
    after[hashes.min(6)..].trim_start_matches([' ', '\t'])
}

/// A list item, `^[ \t]*[-*+][ \t]+`, gets a paragraph of its own.
fn bullet(line: &str) -> String {
    let t = line.trim_start_matches([' ', '\t']);
    if let Some(rest) = t.strip_prefix(['-', '*', '+'])
        && rest.starts_with([' ', '\t'])
    {
        return format!("\n\u{2022} {}", rest.trim_start_matches([' ', '\t']));
    }
    line.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Catalog;

    const FIXTURE: &[u8] = include_bytes!("../../../os/store/testdata/registry.json");

    /// test_mirror.py's China entries: one that matches, one whose hash
    /// doesn't.
    fn cn() -> String {
        let h = |c: char| c.to_string().repeat(64);
        format!(
            r#"{{"apps": [
            {{"download": {{"package": "acidzero", "sha256": "{}",
              "url": "https://cardputer-zero-repo.oss-cn-shenzhen.aliyuncs.com/packages/pool/main/acidzero/acidzero_0.2.0_arm64.deb"}}}},
            {{"download": {{"package": "netclock", "sha256": "{}",
              "url": "https://cardputer-zero-repo.oss-cn-shenzhen.aliyuncs.com/packages/x.deb"}}}}]}}"#,
            h('a'),
            h('0')
        )
    }

    /// The golden files test_mirror.py checks mirror.py against. Without
    /// the debs the device can't see a deb's own name, architecture or
    /// version, so the three entries CI drops for those are listed here:
    /// the engine's `dpkg-deb -f` check and apt refuse them at install.
    #[test]
    fn the_fixture_reads_as_ci_read_it() {
        let l = read(FIXTURE, Some(cn().as_bytes())).unwrap();
        let names: Vec<&str> = l.apps.iter().map(|a| a.package.as_str()).collect();
        assert_eq!(
            names,
            [
                "acidzero", "badver", "needsfoo", "netclock", "oldarch", "renamed"
            ]
        );
        let dropped: Vec<(&str, &str)> = l
            .dropped
            .iter()
            .map(|(p, w)| (p.as_str(), w.as_str()))
            .collect();
        assert_eq!(
            dropped,
            [
                ("evil", "deb URL not on M5's GitHub release"),
                ("twice", "listed twice")
            ]
        );
        let golden = Catalog::parse(include_str!("../../../os/store/testdata/catalog")).unwrap();
        let about = include_str!("../../../os/store/testdata/about");
        for g in &golden.apps {
            let a = l.apps.iter().find(|a| a.package == g.package).unwrap();
            let want = App {
                desktop: String::new(),
                ..g.clone()
            };
            assert_eq!(*a, want);
            let i = l.apps.iter().position(|a| a.package == g.package).unwrap();
            let gold = About::find(about, &g.package).unwrap();
            assert_eq!(l.about[i].description, gold.description);
            let urls: Vec<&str> = l.about[i].shots.iter().map(|s| s.1.as_str()).collect();
            let gold_urls: Vec<&str> = gold.shots.iter().map(|s| s.1.as_str()).collect();
            assert_eq!(urls, gold_urls);
            assert!(l.about[i].shots.iter().all(|s| s.0 == "-"));
        }
        assert_eq!(l.icons.len(), 6);
        assert!(l.icons[0].1.ends_with("/acidzero_icon.png"));
    }

    #[test]
    fn only_schema_2_reads() {
        assert!(read(br#"{"schema_version": 3, "apps": []}"#, None).is_err());
        assert!(read(br#"{"apps": []}"#, None).is_err());
        assert!(read(b"{", None).is_err());
        let empty = read(br#"{"schema_version": 2, "apps": [1, "x"]}"#, None).unwrap();
        assert!(empty.apps.is_empty());
    }

    #[test]
    fn a_bad_china_copy_leaves_its_urls_out() {
        let l = read(FIXTURE, Some(b"not json")).unwrap();
        assert!(l.apps.iter().all(|a| a.cn_url.is_empty()));
        assert_eq!(l.apps.len(), 6);
    }

    /// The fixture as M5's China copy has it: the same entries, every URL
    /// on the mirror.
    fn china_fixture() -> String {
        std::str::from_utf8(FIXTURE)
            .unwrap()
            .replace(ART_ROOT, CN_ROOT)
            .replace(DEB_HOSTS[0], CN_ROOT)
    }

    #[test]
    fn the_china_copy_reads_alone() {
        let gh = read(FIXTURE, None).unwrap();
        let cn = read_cn(china_fixture().as_bytes()).unwrap();
        assert_eq!(gh.apps.len(), cn.apps.len());
        for (g, c) in gh.apps.iter().zip(&cn.apps) {
            assert!(url_ok(&c.url, CN_HOSTS), "{}", c.url);
            assert_eq!(c.url, c.cn_url);
            let same = App {
                url: g.url.clone(),
                cn_url: g.cn_url.clone(),
                ..c.clone()
            };
            assert_eq!(*g, same);
        }
        assert_eq!(gh.icons.len(), cn.icons.len());
        for (g, c) in gh.icons.iter().zip(&cn.icons) {
            assert!(url_ok(&c.1, CN_HOSTS), "{}", c.1);
            assert_eq!(art_key(&c.1), g.1);
            assert_eq!(art_key(&g.1), g.1);
        }
        for (g, c) in gh.about.iter().zip(&cn.about) {
            assert_eq!(g.description, c.description);
            assert_eq!(g.shots.len(), c.shots.len());
            assert!(c.shots.iter().all(|s| url_ok(&s.1, CN_HOSTS)));
        }
    }

    #[test]
    fn each_source_keeps_to_its_own_hosts() {
        let l = read_cn(FIXTURE).unwrap();
        assert!(l.apps.is_empty());
        assert!(
            l.dropped
                .iter()
                .any(|d| d.1 == "deb URL not on M5's China mirror")
        );
        assert!(
            read(china_fixture().as_bytes(), None)
                .unwrap()
                .apps
                .is_empty()
        );
        // GitHub's art in the China copy is left out, its app isn't.
        let mixed = china_fixture().replace(CN_ROOT, ART_ROOT);
        let mixed = mixed.replace(
            &format!("\"url\": \"{ART_ROOT}"),
            &format!("\"url\": \"{CN_ROOT}"),
        );
        let l = read_cn(mixed.as_bytes()).unwrap();
        assert_eq!(l.apps.len(), 6);
        assert!(l.icons.is_empty() && l.about.iter().all(|a| a.shots.is_empty()));
        assert!(read_cn(br#"{"schema_version": 3, "apps": []}"#).is_err());
    }

    #[test]
    fn the_arch_comes_from_the_debs_name() {
        let reg = String::from_utf8(FIXTURE.to_vec())
            .unwrap()
            .replace("acidzero_0.2.0_arm64.deb", "acidzero_0.2.0_armhf.deb")
            .replace("needsfoo_1.0_arm64.deb", "needsfoo_1.0_all.deb")
            .replace("netclock_1.0_arm64.deb", "netclock.deb");
        let l = read(reg.as_bytes(), None).unwrap();
        let why = |p: &str| l.dropped.iter().find(|d| d.0 == p).map(|d| d.1.as_str());
        assert_eq!(why("acidzero"), Some("architecture armhf"));
        assert_eq!(why("needsfoo"), None);
        assert_eq!(why("netclock"), Some("no architecture in the deb's name"));
    }

    #[test]
    fn clean_drops_control_characters_and_caps() {
        assert_eq!(clean("a\tb\r\nc\x1b[31m d", 40), "a b c [31m d");
        assert_eq!(clean("abcdef", 4), "abc\u{2026}");
        assert_eq!(clean("  a\u{2028}\u{a0}b  ", 40), "a b");
        assert_eq!(clean("ab cdef", 4), "ab\u{2026}");
    }

    #[test]
    fn plain_keeps_paragraphs_and_drops_markdown() {
        let s = plain("**Bold** [link](https://x)\r\n\r\n## Head\nline\\nmore");
        assert_eq!(s, "Bold link\\nHead linenmore");
        assert_eq!(plain("![pic](u.png)x [a] (b) [c](d"), "x [a] (b) [c](d");
        assert_eq!(plain("    # code\n####### seven"), "# code # seven");
        assert_eq!(
            plain("* one\n+two\n  - three"),
            "\u{2022} one +two\\n\u{2022} three"
        );
        assert_eq!(plain(" \n\n- x\n\n\n  \t\n## y \\"), "\u{2022} x\\ny \\");
        let p = plain(&"word ".repeat(1000));
        assert_eq!(p.chars().count(), DESCRIPTION_CAP);
        assert!(p.ends_with("word word\u{2026}"));
    }

    #[test]
    fn urls_must_be_https_on_known_hosts() {
        assert!(url_ok(
            "https://github.com/CardputerZero/packages/releases/download/a/b.deb",
            DEB_HOSTS
        ));
        for bad in [
            "http://github.com/CardputerZero/packages/releases/download/a.deb",
            "https://github.com/someone/packages/releases/download/a.deb",
            "https://github.com/CardputerZero/packages/releases/download/a b.deb",
            "https://github.com/CardputerZero/packages/releases/download/a\"b.deb",
        ] {
            assert!(!url_ok(bad, DEB_HOSTS), "{bad}");
        }
    }

    #[test]
    fn english_comes_from_the_en_locale_when_the_top_is_cjk() {
        let a = json::parse(
            "{\"summary\": \"\u{6d77}\u{6218}\", \"title\": \"Battleship\", \
             \"locales\": {\"en\": {\"summary\": \"Naval combat\"}}}"
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(english(&a, "summary"), "Naval combat");
        assert_eq!(english(&a, "title"), "Battleship");
        let b = json::parse("{\"summary\": \"\u{6d77}\"}".as_bytes()).unwrap();
        assert_eq!(english(&b, "summary"), "\u{6d77}");
    }

    #[test]
    fn mangled_registries_never_panic() {
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let china = china_fixture().into_bytes();
        for round in 0..2000 {
            let cn = round % 2 == 1;
            let mut m = if cn { china.clone() } else { FIXTURE.to_vec() };
            for _ in 0..(next() % 4 + 1) {
                let i = next() as usize % m.len();
                m[i] = (next() >> 8) as u8;
            }
            if let Ok(l) = if cn { read_cn(&m) } else { read(&m, None) } {
                let pin = crate::store::Pinned {
                    sha256: "0".repeat(64),
                    size: 1,
                };
                let c = Catalog {
                    date: 1,
                    expires: 2,
                    about: pin.clone(),
                    icons: pin,
                    apps: l.apps,
                };
                let t = c.text();
                assert!(Catalog::parse(&t).is_ok(), "{:?} {t}", Catalog::parse(&t));
            }
        }
    }
}
