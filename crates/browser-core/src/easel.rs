// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Easels (`store::Easel`): canvases of notes and page clips the user keeps per profile, on this
//! device only. A clip is a picture of a page the user has open in the easel's profile, never of
//! a private space, a burner tab or a Lockdown page; easels are never synced (threat model S35).

use crate::tabs::TabKey;
use crate::theme::{Tokens, over};
use shield::ShieldLevel;
use store::{EASEL_CANVAS, Easel, EaselItem, EaselItemKind, Id, MAX_CLIP, MAX_CLIP_URL, MAX_EASEL_TEXT, MAX_LIVE_CLIPS, MIN_EASEL_ITEM, Store};
use url::Url;

pub const INTRO: &str = "Easels keep notes and clips of pages in this profile on this device. Clip the page you are on with Clip to Easel.";
pub const PRIVATE: &str = "Easels belong to a saved profile. Open them outside a private space.";
pub const EMPTY: &str = "No easels yet.";
pub const EMPTY_EASEL: &str = "Add a note, or clip a page with Clip to Easel.";
pub const UNTITLED: &str = "Clips";
pub const NO_CLIP: &str = "Clips are not taken in a private space, a burner tab or on a Lockdown page";
pub const TOO_BIG: &str = "This clip is too large to keep";
pub const CHANGED: &str = "The page changed before it was clipped.";
pub const FAILED: &str = "The page could not be clipped.";
pub const KEEP_LIVE: &str = "Keep Live";
pub const STOP_LIVE: &str = "Stop Live";
pub const REFRESH: &str = "Refresh Live Clips";
pub const LIVE_FULL: &str = "An easel keeps at most 6 live clips.";
const PNG_URL: &str = "data:image/png;base64,";

const NOTE_SIZE: (f32, f32) = (220., 140.);
pub const CLIP_WIDTH: f32 = 320.;
const CLIP_MAX_HEIGHT: f32 = 400.;
const PADDING: f32 = 24.;
const GAP: f32 = 16.;
const PER_ROW: usize = 4;

/// Whether a page may be clipped to an easel: never from a private space or burner tab, whose
/// profile keeps no easels, and never from a page at Lockdown.
pub fn may_clip(private: bool, level: ShieldLevel) -> bool {
    !private && level != ShieldLevel::Lockdown
}

/// The address a clip keeps: an http(s) page, without its credentials.
pub fn clip_url(url: &str) -> Option<String> {
    let mut url = Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())?;
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    Some(url.to_string()).filter(|u| u.len() <= MAX_CLIP_URL)
}

/// Width and height of a PNG from its header, when it is one.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let header = png.get(..24).filter(|h| h.starts_with(b"\x89PNG\r\n\x1a\n") && &h[12..16] == b"IHDR")?;
    let read = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    Some((read(16), read(20))).filter(|(w, h)| *w > 0 && *h > 0)
}

/// The size a clip of a `width` × `height` picture takes on the canvas.
fn clip_size((width, height): (u32, u32)) -> (f32, f32) {
    let h = (CLIP_WIDTH * height as f32 / width as f32).clamp(MIN_EASEL_ITEM, CLIP_MAX_HEIGHT);
    (CLIP_WIDTH, h)
}

/// Where a new item of `size` goes on an easel that has `count` items: rows of `PER_ROW`, kept on
/// the canvas.
fn place(count: usize, (w, h): (f32, f32)) -> (f32, f32, f32, f32) {
    let column = (count % PER_ROW) as f32;
    let row = (count / PER_ROW) as f32;
    let x = PADDING + column * (CLIP_WIDTH + GAP);
    let y = PADDING + row * (CLIP_MAX_HEIGHT / 2. + GAP);
    moved((0., 0., w, h), (x, y))
}

/// `frame` moved by `(dx, dy)`, kept whole on the canvas.
pub fn moved((x, y, w, h): (f32, f32, f32, f32), (dx, dy): (f32, f32)) -> (f32, f32, f32, f32) {
    let (w, h) = (w.clamp(MIN_EASEL_ITEM, EASEL_CANVAS.0), h.clamp(MIN_EASEL_ITEM, EASEL_CANVAS.1));
    ((x + dx).clamp(0., EASEL_CANVAS.0 - w), (y + dy).clamp(0., EASEL_CANVAS.1 - h), w, h)
}

/// The easel a clip goes to: the one used last, or a new one when the profile has none.
fn target(store: &Store, profile: Id) -> Result<Easel, String> {
    let latest = store.easels(profile).map_err(|e| e.to_string())?.into_iter().next();
    match latest {
        Some(easel) => Ok(easel),
        None => store.save_easel(profile, None, UNTITLED).map_err(|_| "The easel could not be made.".to_owned()),
    }
}

/// Adds a clip of `url` to the profile's latest easel; the easel's title, or what to tell the user.
pub fn add_clip(store: &Store, profile: Id, png: Vec<u8>, url: &str) -> Result<String, String> {
    let url = clip_url(url).ok_or_else(|| NO_CLIP.to_owned())?;
    let size = png_size(&png).ok_or_else(|| "The clip could not be read.".to_owned())?;
    if png.len() > MAX_CLIP {
        return Err(TOO_BIG.into());
    }
    let easel = target(store, profile)?;
    let count = store.easel_items(profile, easel.id).map_err(|e| e.to_string())?.len();
    let item = EaselItem {
        id: 0,
        easel_id: easel.id,
        kind: EaselItemKind::Clip,
        live: false,
        frame: place(count, clip_size(size)),
        text: String::new(),
        url,
        image: Some(png),
    };
    store.add_easel_item(profile, easel.id, &item).map_err(|_| "The easel is full.".to_owned())?;
    Ok(easel.title)
}

/// A clip asked of a tab's visible page, waiting for the picture its `snapshotRect` answer carries.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingClip {
    pub key: TabKey,
    pub seq: u64,
    profile: Id,
    url: String,
}

impl PendingClip {
    /// A clip of `key`'s page at `url` in `profile` at Shield `level`, or what to tell the user.
    pub fn ask(key: TabKey, seq: u64, profile: Option<Id>, url: Option<&str>, level: ShieldLevel) -> Result<Self, &'static str> {
        let (Some(profile), Some(url)) = (profile, url.filter(|u| clip_url(u).is_some())) else { return Err(NO_CLIP) };
        if !may_clip(key.private, level) {
            return Err(NO_CLIP);
        }
        Ok(PendingClip { key, seq, profile, url: url.to_owned() })
    }

    pub fn answers(&self, key: TabKey, seq: Option<u64>) -> bool {
        key == self.key && seq == Some(self.seq)
    }

    /// Keeps `png`, a `data:image/png;base64,` address, when the tab still shows the same page in
    /// the same profile below Lockdown; the easel's title, or what to tell the user.
    pub fn finish(&self, store: &Store, profile: Option<Id>, url: Option<&str>, level: ShieldLevel, png: Option<&str>) -> Result<String, String> {
        if profile != Some(self.profile) || url != Some(self.url.as_str()) || !may_clip(self.key.private, level) {
            return Err(CHANGED.into());
        }
        let png = png
            .and_then(|p| engine::still::fit(p, (2 * CLIP_WIDTH as u32, u32::MAX)))
            .and_then(|p| p.strip_prefix(PNG_URL).and_then(engine::agent_scripts::unbase64))
            .ok_or_else(|| FAILED.to_owned())?;
        add_clip(store, self.profile, png, &self.url)
    }
}

/// A clip's picture as an address an image view shows.
pub fn image_url(store: &Store, profile: Id, item: Id) -> Option<String> {
    let png = store.easel_image(profile, item).ok().flatten()?;
    Some(format!("{PNG_URL}{}", engine::agent_scripts::base64(&png)))
}

/// Adds a note to the profile's easel `easel`; what to tell the user when it cannot.
pub fn add_note(store: &Store, profile: Id, easel: Id, text: &str) -> Result<Id, String> {
    if text.trim().is_empty() {
        return Err("Write some text.".into());
    }
    if text.len() > MAX_EASEL_TEXT {
        return Err(format!("A note holds up to {} KB.", MAX_EASEL_TEXT / 1024));
    }
    let count = store.easel_items(profile, easel).map_err(|e| e.to_string())?.len();
    let item = EaselItem {
        id: 0,
        easel_id: easel,
        kind: EaselItemKind::Note,
        live: false,
        frame: place(count, NOTE_SIZE),
        text: text.into(),
        url: String::new(),
        image: None,
    };
    store.add_easel_item(profile, easel, &item).map_err(|_| "The note could not be added.".to_owned())
}

/// An easel with everything on it, held so a deletion can be undone.
pub struct Kept {
    easel: Easel,
    items: Vec<EaselItem>,
}

impl Kept {
    pub fn of(store: &Store, profile: Id, easel: Id) -> Option<Kept> {
        let found = store.easels(profile).ok()?.into_iter().find(|e| e.id == easel)?;
        let mut items = store.easel_items(profile, easel).ok()?;
        for item in &mut items {
            item.image = store.easel_image(profile, item.id).ok()?;
        }
        Some(Kept { easel: found, items })
    }

    /// Puts it back as a new easel; its id.
    pub fn restore(&self, store: &Store) -> Option<Id> {
        let profile = self.easel.profile_id;
        let easel = store.save_easel(profile, None, &self.easel.title).ok()?.id;
        for item in &self.items {
            let id = store.add_easel_item(profile, easel, &EaselItem { live: false, ..item.clone() }).ok()?;
            if item.live {
                store.set_easel_live(profile, id, true).ok();
            }
        }
        Some(easel)
    }
}

/// Makes the profile's clip `item` live, or a plain clip again, or says why not.
pub fn set_live(store: &Store, profile: Id, item: Id, live: bool) -> Result<(), &'static str> {
    store.set_easel_live(profile, item, live).map_err(|_| LIVE_FULL)
}

/// The live clips of an easel taken again, one after another, when the user opens the easel or
/// presses `REFRESH`, never by itself (threat model S35). The shell loads each address in a hidden
/// view of the easel's profile with its Shield rules, every address and redirect hop passing
/// `Refresh::may_load`, and hands back the picture of the page it shows.
#[derive(Clone, Debug)]
pub struct Refresh {
    profile: Id,
    queue: Vec<(Id, Url)>,
    current: Option<(Id, Url)>,
}

impl Refresh {
    /// A refresh of the live clips of the profile's easel `easel` and the first address to load;
    /// none when no live clip may load now.
    pub fn start(store: &Store, profile: Id, easel: Id, level_of: impl Fn(&Url) -> ShieldLevel) -> Option<(Self, Url)> {
        let mut queue: Vec<(Id, Url)> = store
            .easel_items(profile, easel)
            .ok()?
            .into_iter()
            .filter(|i| i.live)
            .take(MAX_LIVE_CLIPS)
            .filter_map(|i| Url::parse(&i.url).ok().filter(|u| Self::may_load(u, &level_of)).map(|u| (i.id, u)))
            .collect();
        queue.reverse();
        let mut refresh = Refresh { profile, queue, current: None };
        let first = refresh.next()?;
        Some((refresh, first))
    }

    pub fn profile(&self) -> Id {
        self.profile
    }

    /// The clip being taken again now.
    pub fn item(&self) -> Option<Id> {
        self.current.as_ref().map(|(id, _)| *id)
    }

    /// Whether the hidden view may load `url`, as an address or a redirect hop: a web page that is
    /// no local file or home-network address (S10) and whose site is not at Lockdown.
    pub fn may_load(url: &Url, level_of: impl Fn(&Url) -> ShieldLevel) -> bool {
        crate::browse::Browse::may_load(url, level_of)
    }

    /// Keeps `png`, a `data:image/png;base64,` picture of the page the view shows at `shown`, as
    /// the current clip's, when that page may still load; gives the next address to load.
    pub fn taken(&mut self, store: &Store, shown: &Url, level_of: impl Fn(&Url) -> ShieldLevel, png: Option<&str>) -> Option<Url> {
        if let Some((item, _)) = self.current.take()
            && Self::may_load(shown, level_of)
            && let Some(png) = png
                .and_then(|p| engine::still::fit(p, (2 * CLIP_WIDTH as u32, u32::MAX)))
                .and_then(|p| p.strip_prefix(PNG_URL).and_then(engine::agent_scripts::unbase64))
        {
            store.refresh_easel_clip(self.profile, item, &png).ok();
        }
        self.next()
    }

    /// Leaves the current clip as it was, its page failed or took too long, and gives the next
    /// address to load.
    pub fn skipped(&mut self) -> Option<Url> {
        self.current = None;
        self.next()
    }

    fn next(&mut self) -> Option<Url> {
        self.current = self.queue.pop();
        self.current.as_ref().map(|(_, url)| url.clone())
    }
}

/// How many of its newest items an easel shows on the wall, and the first one there.
pub const FACE: usize = 5;
pub const FIRST_FACE: usize = 8;
const FACE_LARGEST: f32 = 1.2;
const TURNS: [f32; 4] = [-2., 2.5, 1.5, -1.2];

/// An item on the wall's small picture of its easel: which one, where, and how far it is turned, in
/// degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Faced {
    pub item: usize,
    pub frame: (f32, f32, f32, f32),
    pub turn: f32,
}

/// The newest `most` of an easel's items on a board of `size` on the wall, and their scale: they lie
/// as on the easel, as large as fits, each turned a little as if pinned by hand.
pub fn face(items: &[EaselItem], size: (f32, f32), most: usize) -> (f32, Vec<Faced>) {
    let shown = &items[items.len().saturating_sub(most)..];
    let Some(first) = shown.first() else { return (1., Vec::new()) };
    let all = shown.iter().fold((first.frame.0, first.frame.1, 0f32, 0f32), |(l, t, r, b), i| {
        let (x, y, w, h) = i.frame;
        (l.min(x), t.min(y), r.max(x + w), b.max(y + h))
    });
    let (wide, tall) = ((all.2 - all.0).max(1.), (all.3 - all.1).max(1.));
    let scale = (size.0 / wide).min(size.1 / tall).clamp(0., FACE_LARGEST);
    let (left, top) = ((size.0 - wide * scale) / 2., (size.1 - tall * scale) / 2.);
    let faced = shown.iter().enumerate().map(|(ix, i)| {
        let (x, y, w, h) = i.frame;
        let frame = (left + (x - all.0) * scale, top + (y - all.1) * scale, w * scale, h * scale);
        Faced { item: items.len() - shown.len() + ix, frame, turn: TURNS[i.id.rem_euclid(4) as usize] }
    });
    (scale, faced.collect())
}

/// A picture at half its size, for a board on the wall.
pub fn halved((w, h): (u32, u32), rgba: &[u8]) -> Option<((u32, u32), Vec<u8>)> {
    let half = (w / 2, h / 2);
    let pixels = rgba.as_chunks::<4>().0;
    if half.0 == 0 || half.1 == 0 || pixels.len() != w as usize * h as usize {
        return None;
    }
    let mut out = Vec::with_capacity(half.0 as usize * half.1 as usize * 4);
    for y in 0..half.1 as usize {
        for x in 0..half.0 as usize {
            let at = |dx: usize, dy: usize| pixels[(2 * y + dy) * w as usize + 2 * x + dx];
            let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            out.extend((0..4).map(|part| (four.iter().map(|p| u32::from(p[part])).sum::<u32>() / 4) as u8));
        }
    }
    Some((half, out))
}

/// The paper of a note and the ink on it; the theme's own surface in High Contrast.
pub fn paper(t: &Tokens, light: bool) -> [u32; 2] {
    match (t.outlined(), light) {
        (true, _) => [over(t.surface, t.page | 0xff), t.text],
        (false, true) => [0xfff3c9ff, 0x4a3d10ff],
        (false, false) => [0x4a4122ff, 0xf8ecc0ff],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(width.to_be_bytes());
        png.extend(height.to_be_bytes());
        png
    }

    use crate::theme;

    fn item(id: Id, frame: (f32, f32, f32, f32)) -> EaselItem {
        EaselItem { id, easel_id: 1, kind: EaselItemKind::Note, live: false, frame, text: "x".into(), url: String::new(), image: None }
    }

    #[test]
    fn a_board_shows_the_newest_items_as_they_lie_and_all_within_it() {
        let items: Vec<_> = (0..9).map(|n| item(n, (3000. - 300. * n as f32, 200. * n as f32, 220., 140.))).collect();
        for size in [(600., 500.), (120., 90.)] {
            let (scale, faced) = face(&items, size, FACE);
            assert_eq!(faced.iter().map(|f| f.item).collect::<Vec<_>>(), [4, 5, 6, 7, 8]);
            assert!(
                faced
                    .iter()
                    .all(|f| f.frame.0 >= -0.01 && f.frame.1 >= -0.01 && f.frame.0 + f.frame.2 <= size.0 + 0.01 && f.frame.1 + f.frame.3 <= size.1 + 0.01)
            );
            assert!(faced.windows(2).all(|f| f[1].frame.0 < f[0].frame.0 && f[1].frame.1 > f[0].frame.1));
            assert!((faced[0].frame.2 - 220. * scale).abs() < 0.01);
        }
        let (scale, faced) = face(&items[..1], (600., 500.), FACE);
        assert!(scale == FACE_LARGEST && (faced[0].frame.0 - (600. - 220. * scale) / 2.).abs() < 0.01, "one note is not blown up");
        assert!(face(&[], (600., 500.), FACE).1.is_empty());
    }

    #[test]
    fn a_picture_is_halved_by_the_mean_of_four_pixels() {
        let rgba: Vec<u8> = [0u8, 100, 200, 100, 40, 40].iter().flat_map(|v| [*v, *v, *v, 255]).collect();
        assert_eq!(halved((3, 2), &rgba), Some(((1, 1), vec![60, 60, 60, 255])));
        assert_eq!(halved((1, 6), &rgba), None);
        assert_eq!(halved((4, 4), &rgba), None, "not that many pixels");
    }

    #[test]
    fn a_note_reads_on_its_paper_in_every_theme() {
        for (id, css) in theme::BUILT_IN {
            let theme = theme::parse(css, theme::Source::BuiltIn).unwrap();
            let [paper, ink] = paper(&theme.tokens, theme.meta.scheme == theme::Scheme::Light);
            assert!(theme::contrast(ink, paper) >= 4.5, "{id}");
        }
    }

    #[test]
    fn only_a_saved_profiles_page_below_lockdown_is_clipped() {
        assert!(may_clip(false, ShieldLevel::Strict));
        assert!(!may_clip(true, ShieldLevel::Standard), "private spaces and burner tabs");
        assert!(!may_clip(false, ShieldLevel::Lockdown));
    }

    #[test]
    fn a_clip_keeps_a_web_address_without_credentials() {
        assert_eq!(clip_url("https://me:pw@a.test/p?q#f").as_deref(), Some("https://a.test/p?q#f"));
        for url in ["file:///etc/hosts", "javascript:alert(1)", "data:text/html,x", "tarn://settings", "about:blank", "not a url"] {
            assert_eq!(clip_url(url), None, "{url}");
        }
        assert_eq!(clip_url(&format!("https://a.test/{}", "a".repeat(MAX_CLIP_URL))), None);
    }

    #[test]
    fn a_pngs_size_comes_from_its_header_and_sets_the_clips() {
        assert_eq!(png_size(&png(800, 600)), Some((800, 600)));
        assert_eq!(png_size(b"GIF89a"), None);
        assert_eq!(png_size(&png(0, 600)), None);
        assert_eq!(clip_size((800, 600)), (CLIP_WIDTH, 240.));
        assert_eq!(clip_size((10, 100_000)), (CLIP_WIDTH, CLIP_MAX_HEIGHT));
        assert_eq!(clip_size((100_000, 1)), (CLIP_WIDTH, MIN_EASEL_ITEM));
    }

    #[test]
    fn items_are_placed_in_rows_and_stay_on_the_canvas() {
        assert_eq!(place(0, NOTE_SIZE), (PADDING, PADDING, NOTE_SIZE.0, NOTE_SIZE.1));
        assert_eq!(place(1, NOTE_SIZE).0, PADDING + CLIP_WIDTH + GAP);
        assert_eq!(place(PER_ROW, NOTE_SIZE).1, PADDING + CLIP_MAX_HEIGHT / 2. + GAP);
        let far = place(10_000, NOTE_SIZE);
        assert!(far.1 + far.3 <= EASEL_CANVAS.1);
        assert_eq!(moved((10., 10., 100., 100.), (-50., 5.)), (0., 15., 100., 100.));
        assert_eq!(moved((0., 0., 100., 100.), (1e9, 1e9)), (EASEL_CANVAS.0 - 100., EASEL_CANVAS.1 - 100., 100., 100.));
    }

    #[test]
    fn clips_and_notes_land_on_the_latest_easel_of_a_saved_profile() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        assert_eq!(add_clip(&store, profile, png(800, 600), "https://a.test/").unwrap(), UNTITLED);
        let easel = store.easels(profile).unwrap()[0].id;
        add_note(&store, profile, easel, "idea").unwrap();
        let items = store.easel_items(profile, easel).unwrap();
        assert_eq!(items.iter().map(|i| i.kind).collect::<Vec<_>>(), [EaselItemKind::Clip, EaselItemKind::Note]);
        assert_ne!(items[0].frame, items[1].frame);
        assert!(add_clip(&store, profile, png(800, 600), "file:///x").is_err());
        assert!(add_clip(&store, profile, b"nope".to_vec(), "https://a.test/").is_err());
        assert!(add_note(&store, profile, easel, " ").is_err());
        let private = store.create_profile("Private", "u-p", true).unwrap().id;
        assert!(add_clip(&store, private, png(800, 600), "https://a.test/").is_err());
        assert!(store.easels(private).unwrap().is_empty());
    }

    #[test]
    fn a_deleted_easel_comes_back_with_its_notes_and_pictures() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        add_clip(&store, profile, png(800, 600), "https://a.test/").unwrap();
        let easel = store.easels(profile).unwrap()[0].id;
        add_note(&store, profile, easel, "idea").unwrap();
        set_live(&store, profile, store.easel_items(profile, easel).unwrap()[0].id, true).unwrap();
        let kept = Kept::of(&store, profile, easel).unwrap();
        store.delete_easel(profile, easel).unwrap();
        let back = kept.restore(&store).unwrap();
        let items = store.easel_items(profile, back).unwrap();
        assert_eq!(
            items.iter().map(|i| (i.kind, i.live, i.text.as_str())).collect::<Vec<_>>(),
            [(EaselItemKind::Clip, true, ""), (EaselItemKind::Note, false, "idea")]
        );
        assert_eq!(store.easel_image(profile, items[0].id).unwrap(), Some(png(800, 600)));
    }

    #[test]
    fn live_clips_refresh_only_their_own_pages_off_lockdown_and_the_home_network() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        let picture = |w: u32, h: u32| {
            format!("{PNG_URL}{}", engine::agent_scripts::base64(&engine::favicon::png_from_premultiplied(w, h, vec![255; (w * h * 4) as usize]).unwrap()))
        };
        let clip = |url: &str| {
            add_clip(&store, profile, png(800, 600), url).unwrap();
            store.easel_items(profile, store.easels(profile).unwrap()[0].id).unwrap().last().unwrap().id
        };
        let (news, bank, router, plain) = (clip("https://news.test/"), clip("https://bank.test/"), clip("http://192.168.1.1/"), clip("https://plain.test/"));
        let easel = store.easels(profile).unwrap()[0].id;
        let level = |u: &Url| if u.host_str() == Some("bank.test") { ShieldLevel::Lockdown } else { ShieldLevel::Standard };
        assert!(Refresh::start(&store, profile, easel, level).is_none(), "no live clip, no load");
        for id in [news, bank, router] {
            set_live(&store, profile, id, true).unwrap();
        }
        assert_eq!(LIVE_FULL, format!("An easel keeps at most {MAX_LIVE_CLIPS} live clips."));
        let (mut refresh, first) = Refresh::start(&store, profile, easel, level).unwrap();
        assert_eq!(first.as_str(), "https://news.test/", "the Lockdown and home-network clips load nothing");
        assert_eq!(refresh.item(), Some(news));
        let redirected = Url::parse("http://10.0.0.2/").unwrap();
        assert_eq!(refresh.taken(&store, &redirected, level, Some(&picture(1280, 800))), None, "one page only");
        assert_eq!(png_size(&store.easel_image(profile, news).unwrap().unwrap()), Some((800, 600)), "a home-network page is not kept");
        let (mut again, first) = Refresh::start(&store, profile, easel, level).unwrap();
        assert_eq!(again.taken(&store, &first, level, Some(&picture(1280, 800))), None);
        assert_eq!(png_size(&store.easel_image(profile, news).unwrap().unwrap()), Some((640, 400)), "kept at the clip's width");
        assert_eq!(png_size(&store.easel_image(profile, plain).unwrap().unwrap()), Some((800, 600)), "a plain clip stays");
        let (mut skipped, _) = Refresh::start(&store, profile, easel, level).unwrap();
        assert_eq!(skipped.skipped(), None);
        assert_eq!(skipped.item(), None);
    }

    #[test]
    fn a_pending_clip_keeps_its_picture_only_while_the_tab_shows_the_same_page() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u1", false).unwrap().id;
        let key = TabKey { private: false, id: 7 };
        let url = "https://a.test/";
        let picture = |w: u32, h: u32| {
            format!("{PNG_URL}{}", engine::agent_scripts::base64(&engine::favicon::png_from_premultiplied(w, h, vec![255; (w * h * 4) as usize]).unwrap()))
        };
        let data = picture(1280, 960);
        assert_eq!(PendingClip::ask(TabKey { private: true, id: 7 }, 1, Some(profile), Some(url), ShieldLevel::Standard), Err(NO_CLIP));
        assert_eq!(PendingClip::ask(key, 1, Some(profile), Some(url), ShieldLevel::Lockdown), Err(NO_CLIP));
        assert_eq!(PendingClip::ask(key, 1, None, Some(url), ShieldLevel::Standard), Err(NO_CLIP));
        assert_eq!(
            PendingClip::ask(key, 1, Some(profile), Some("tarn://start"), ShieldLevel::Standard),
            Err(NO_CLIP),
            "a page that is not on the web takes no still"
        );
        let clip = PendingClip::ask(key, 1, Some(profile), Some(url), ShieldLevel::Standard).unwrap();
        assert!(clip.answers(key, Some(1)) && !clip.answers(key, Some(2)) && !clip.answers(TabKey { private: false, id: 8 }, Some(1)));
        let changed = [
            (Some(profile + 1), Some(url), ShieldLevel::Standard),
            (Some(profile), Some("https://b.test/"), ShieldLevel::Standard),
            (Some(profile), Some(url), ShieldLevel::Lockdown),
        ];
        for (p, u, level) in changed {
            assert_eq!(clip.finish(&store, p, u, level, Some(&data)), Err(CHANGED.into()));
        }
        assert_eq!(clip.finish(&store, Some(profile), Some(url), ShieldLevel::Strict, None), Err(FAILED.into()));
        assert_eq!(clip.finish(&store, Some(profile), Some(url), ShieldLevel::Strict, Some("data:image/gif;base64,AAAA")), Err(FAILED.into()));
        assert!(store.easels(profile).unwrap().is_empty());
        assert_eq!(clip.finish(&store, Some(profile), Some(url), ShieldLevel::Strict, Some(&data)), Ok(UNTITLED.into()));
        let easel = store.easels(profile).unwrap()[0].id;
        let item = store.easel_items(profile, easel).unwrap()[0].id;
        let kept = store.easel_image(profile, item).unwrap().unwrap();
        assert_eq!(png_size(&kept), Some((640, 480)), "a clip is kept at most twice its width on the canvas, as on macOS");
        assert_eq!(image_url(&store, profile, item), Some(format!("{PNG_URL}{}", engine::agent_scripts::base64(&kept))));
        assert_eq!(image_url(&store, profile + 1, item), None);
    }
}
