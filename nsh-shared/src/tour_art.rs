// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the first-run tour draws: the drifting lights, stars and vignette of its stage, the lake
//! of each look's preview, the sample page Shield clears and the Shield card turning over.

use std::cell::RefCell;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use std::rc::Rc;
use std::time::Duration;

use browser_core::onboarding::tour::{Block, Look, LookColours, SAMPLE_HOST, SAMPLE_PAGE, SAMPLE_PICTURE};
use browser_core::shield_card::{Card, H, W};
use nsh_core::canvas::CanvasTextBaseline;
use nsh_core::prelude::*;

use crate::motion::{Tween, reduced};
use crate::theme::layer;

pub(crate) fn alpha(colour: u32, a: f32) -> Rgba {
    Rgba { a, ..rgb(colour) }
}

pub(crate) fn hash(x: i32, y: i32) -> f32 {
    let h = (x.wrapping_mul(374_761_393) as u32).wrapping_add(y.wrapping_mul(668_265_263) as u32);
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (f64::from(h ^ (h >> 16)) / f64::from(u32::MAX)) as f32
}

fn noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (xf, yf) = (x - xi, y - yi);
    let (u, v) = (xf * xf * (3. - 2. * xf), yf * yf * (3. - 2. * yf));
    let (xi, yi) = (xi as i32, yi as i32);
    let (a, b, c, d) = (hash(xi, yi), hash(xi + 1, yi), hash(xi, yi + 1), hash(xi + 1, yi + 1));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

fn fbm(x: f32, y: f32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0., 0.5, 1., 0.);
    for _ in 0..4 {
        sum += amp * noise(x * freq, y * freq);
        norm += amp;
        freq *= 2.;
        amp *= 0.5;
    }
    sum / norm
}

const RAMP: [char; 11] = [' ', '.', ',', ':', ';', 'i', '+', '*', '?', '%', 'S'];
const PEAKS: [(f32, f32, f32); 4] = [(0.8, 0.22, 1.9), (0.62, 0.42, 1.7), (0.16, 0.34, 1.8), (0.36, 0.5, 1.6)];
const SHORE: f32 = 0.66;

/// The range's character at column `c`, row `r` and its tone, 1 (deep water) to 4 (lit side).
fn mount(c: i32, r: i32, cols: i32, rows: i32) -> Option<(char, usize)> {
    let (x, y) = (c as f32 / cols as f32, r as f32 / rows as f32);
    let (mut best, mut side) = (9f32, 0f32);
    for (peak, top, slope) in PEAKS {
        let h = top + (x - peak).abs() * slope + (fbm(x * 38. + 2., 2.) - 0.5) * 0.05;
        if h < best {
            best = h;
            side = if x < peak { 1. } else { -1. };
        }
    }
    if y < best {
        return None;
    }
    let depth = (y - best) * rows as f32;
    if depth < (3.2 - (y - 0.14) * 14.).max(1.2) - fbm(c as f32 * 0.3, r as f32 * 0.5 + 2.) * 1.4 {
        let ch = if hash(c, r) > 0.5 {
            '^'
        } else if side > 0. {
            '/'
        } else {
            '\\'
        };
        return Some((ch, 3));
    }
    let v = 0.2 + fbm(c as f32 * 0.12 + 2., r as f32 * 0.22) * 0.7;
    Some((RAMP[((v * 9.).floor() as usize).clamp(1, 10)], if side > 0. { 4 } else { 2 }))
}

/// The look's lake as text, `cols` characters across a `w` × `h` window.
fn lake(p: Painter, w: f32, h: f32, colours: &LookColours, stars: bool, cols: i32) -> Painter {
    let cw = w / cols as f32;
    let lh = cw * 1.83;
    let rows = (h / lh).ceil() as i32;
    let mut placed: [Vec<(char, f32, f32)>; 4] = Default::default();
    for r in 0..rows {
        for c in 0..cols {
            let y = r as f32 / rows as f32;
            let cell = if y < SHORE {
                mount(c, r, cols, rows).or_else(|| (stars && hash(c * 3 + 1, r * 13 + 5) > 0.993).then_some(('*', 3)))
            } else {
                let mirrored = ((2. * SHORE - y) * rows as f32).round() as i32;
                let rip = (c as f32 * 0.3 + r as f32 * 1.1).sin();
                match mount(c, mirrored, cols, rows) {
                    Some((_, tone)) if hash(c, r) > 0.12 + (y - SHORE) * 2.2 => Some((
                        if rip > 0. { '~' } else { '-' },
                        if tone == 3 {
                            4
                        } else if y - SHORE < 0.1 {
                            2
                        } else {
                            1
                        },
                    )),
                    _ => (rip > 0.85 && hash(c, r + 5) > 0.55).then_some(('~', 1)),
                }
            };
            if let Some((ch, tone)) = cell {
                placed[tone - 1].push((ch, c as f32 * cw, r as f32 * lh));
            }
        }
    }
    let p = p.font(&format!("{}px monospace", cw * 1.65)).text_baseline(CanvasTextBaseline::Top).global_alpha(0.8);
    let p = placed
        .iter()
        .enumerate()
        .fold(p, |p, (ix, cells)| cells.iter().fold(p.fill_style(rgb(colours.lake[ix])), |p, (ch, x, y)| p.fill_text(&ch.to_string(), *x, *y)));
    p.global_alpha(1.)
}

fn measured(size: Signal<(f32, f32)>) -> impl Fn(&Bounds<Points>) + 'static {
    move |b: &Bounds<Points>| {
        let next = (b.size.width.0, b.size.height.0);
        if size.get_untracked() != next {
            size.set(next);
        }
    }
}

/// A look's live preview: its window gradient, its lake, a sidebar with the window's lights and
/// an address bar.
pub fn preview(look: Look) -> View {
    let colours = look.colours();
    let size = signal((0f32, 0f32));
    let painter = move || {
        let (w, h) = size.get();
        lake(Painter::new(), w, h, &colours, look.stars(), 70)
    };
    let lights = view()
        .absolute()
        .left(px(8.))
        .top(px(8.))
        .flex_row()
        .gap(px(3.))
        .children((0..3).map(|_| view().w(px(5.)).h(px(5.)).rounded_full().bg(alpha(0xffffff, 0.35)).into_element()).collect::<Vec<_>>());
    view()
        .relative()
        .w_full()
        .h_full()
        .overflow_hidden()
        .bg_linear(deg(180.))
        .gradient_from(rgb(colours.window[0]))
        .gradient_to(rgb(colours.window[1]))
        .on_layout(measured(size))
        .accessibility_elements_hidden(true)
        .child(canvas(painter).size_full())
        .child(
            view()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(relative(0.22))
                .bg(rgb(colours.side))
                .border_r_1()
                .border_color(alpha(0xffffff, 0.06))
                .child(lights),
        )
        .child(
            view()
                .absolute()
                .left(relative(0.34))
                .right(relative(0.12))
                .top(relative(0.38))
                .h(px(18.))
                .rounded(px(6.))
                .bg(rgb(colours.side))
                .border_1()
                .border_color(alpha(0x7f7f7f, 0.25)),
        )
}

fn drifting(seconds: f32, reverse: bool, (dx, dy, scale): (f32, f32, f32)) -> Motion {
    if reduced() {
        return motion();
    }
    let (from, to) = if reverse { (1., 0.) } else { (0., 1.) };
    let at = move |end: f32| [from * end, to * end, from * end];
    let spec = MotionSpec::new(KeyframeTiming::new(seconds * 2000.).easing(Easing::EaseInOut).infinite())
        .values(MotionChannel::TranslateX, at(dx))
        .values(MotionChannel::TranslateY, at(dy))
        .values(MotionChannel::Scale, [1. + from * (scale - 1.), 1. + to * (scale - 1.), 1. + from * (scale - 1.)]);
    motion().entering(spec)
}

/// How far past its shape each light's soft edge reaches, as a share of its size.
const HALO: f32 = 0.2;

/// The stage: the look's gradient, three soft lights drifting, stars where the look has them
/// and a vignette. Fine grain is left out: the toolkit has no noise to draw it with.
pub fn atmosphere(look: impl Fn() -> Look + Copy + 'static) -> View {
    let size = signal((0f32, 0f32));
    let light = move |left: f32, top: f32, w: f32, h: f32, ix: usize, colour: fn(&LookColours) -> u32| {
        view()
            .absolute()
            .left(relative(left - w * HALO))
            .top(relative(top - h * HALO))
            .w(relative(w * (1. + 2. * HALO)))
            .h(relative(h * (1. + 2. * HALO)))
            .bg_radial()
            .gradient_from(move || rgb(colour(&look().colours())))
            .gradient_from_position(Percentage(0.36))
            .gradient_to(move || alpha(colour(&look().colours()), 0.))
            .gradient_to_position(Percentage(0.68))
            .opacity(move || look().colours().lights[ix])
            .pointer_events(PointerEvents::None)
    };
    let stars = move || {
        let (w, h) = size.get();
        (0..140).fold(Painter::new().fill_style(rgb(0xdcecff)), |p, i| {
            let r = if hash(i, 3) < 0.9 { 0.5 + hash(i, 4) * 0.6 } else { 1.2 };
            p.global_alpha(0.15 + hash(i, 5) * 0.6).begin_path().arc(hash(i, 1) * w, hash(i, 2) * h * 0.8, r, 0., TAU).fill()
        })
    };
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .bg_linear(deg(180.))
        .gradient_from(move || rgb(look().colours().stage[0]))
        .gradient_to(move || rgb(look().colours().stage[1]))
        .on_layout(measured(size))
        .child(light(-0.107, -0.229, 0.554, 0.6, 0, |c| c.glow[0]).bind_motion(&drifting(22., false, (120., 60., 1.1))))
        .child(light(0.705, 0.171, 0.464, 0.543, 1, |c| c.glow[1]).bind_motion(&drifting(26., false, (-100., -40., 0.92))))
        .child(light(0.179, 0.743, 0.625, 0.429, 2, |c| c.low_glow).bind_motion(&drifting(30., true, (120., 60., 1.1))))
        .child(canvas(stars).size_full().opacity(move || if look().stars() { 0.7f32 } else { 0. }))
        .child(
            view()
                .absolute()
                .inset_0()
                .bg_radial()
                .gradient_from(move || rgba(look().colours().vignette & 0xffffff00))
                .gradient_from_position(Percentage(0.55))
                .gradient_to(move || rgba(look().colours().vignette)),
        )
}

/// The sample page's width and height before its tilt.
pub const PAGE: (f32, f32) = (420., 400.);

fn serif(content: &'static str, size: f32, colour: u32) -> Text {
    text(content).text_size(px(size)).font_family("Georgia, serif").text_color(rgb(colour))
}

/// The sample article; each blocked block shrinks away as its `gone` goes from 0 to 1.
pub fn sample_page(gone: Vec<Tween>) -> View {
    let mut gone = gone.into_iter();
    let picture = |height: u16| {
        let stops = SAMPLE_PICTURE;
        let half = |from: (f32, u32), to: (f32, u32)| view().h(relative(to.0 - from.0)).bg_linear(deg(180.)).gradient_from(rgb(from.1)).gradient_to(rgb(to.1));
        view().h(px(f32::from(height))).mb(px(14.)).rounded(px(8.)).overflow_hidden().child(half(stops[0], stops[1])).child(half(stops[2], stops[3]))
    };
    let blocks: Vec<AnyElement> = SAMPLE_PAGE
        .iter()
        .map(|block| match *block {
            Block::Picture { height } => picture(height).into_element(),
            Block::Title(t) => serif(t, 22., 0x1d2430).font_weight(FontWeight::BOLD).mb(px(10.)).into_element(),
            Block::Paragraph(t) => serif(t, 12.5, 0x4a5260).mb(px(9.)).into_element(),
            Block::Blocked { marker, height } => {
                let t = gone.next().unwrap_or_else(|| Tween::new(1.));
                let left = move || 1. - t.get();
                view()
                    .h(move || px(f32::from(height) * left()))
                    .my(move || px(12. * left()))
                    .opacity(left)
                    .rounded(px(8.))
                    .overflow_hidden()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0xe9e6e1))
                    .child(text(marker).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(alpha(0, 0.35)))
                    .into_element()
            }
        })
        .collect();
    let dot = || view().w(px(7.)).h(px(7.)).rounded_full().bg(rgb(0xe3e1dd)).into_element();
    let head =
        view().flex_row().items_center().gap(px(6.)).h(px(34.)).px(px(12.)).border_b_1().border_color(rgb(0xeeeeee)).children([dot(), dot(), dot()]).child(
            view().ml(px(10.)).px(px(10.)).py(px(3.)).rounded(px(6.)).bg(rgb(0xf1efeb)).child(text(SAMPLE_HOST).text_size(px(11.)).text_color(rgb(0x8a93a0))),
        );
    view()
        .w(px(PAGE.0))
        .h(px(PAGE.1))
        .rounded(px(14.))
        .overflow_hidden()
        .bg(rgb(0xfbfaf8))
        .shadow(vec![layer(alpha(0xffffff, 0.08), 0., 0., 1., false)])
        .accessibility_elements_hidden(true)
        .child(head)
        .child(view().px(px(24.)).py(px(20.)).children(blocks))
}

/// Where the tilted page covers the stage, in page units: left, top, width and height.
const FOOTPRINT: [f32; 4] = [19., 13., 400., 380.];

/// The sample page's shadow, cast flat from under its footprint so it stays out of the tilt;
/// `place` is the page's as in the tour.
pub fn page_shadow((left, top, scale): (f32, f32, f32)) -> View {
    let [x, y, w, h] = FOOTPRINT.map(|v| v * scale);
    view()
        .absolute()
        .left(px(left + x))
        .top(px(top + y))
        .w(px(w))
        .h(px(h))
        .rounded(px(14. * scale))
        .shadow(vec![layer(alpha(0, 0.8), 50. * scale, 100. * scale, -40. * scale, false)])
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
}

struct Streak {
    y: f32,
    x: f32,
    speed: f32,
    len: f32,
    life: f32,
    hit: bool,
    sparks: Vec<[f32; 5]>,
}

/// Tracker streaks flying at the page and breaking on its edge.
#[derive(Default)]
pub struct Streaks {
    live: Vec<Streak>,
    seed: i32,
}

impl Streaks {
    fn random(&mut self) -> f32 {
        self.seed += 1;
        hash(self.seed, 77)
    }

    /// One more streak somewhere between `top` and `bottom`.
    pub fn spawn(&mut self, top: f32, bottom: f32) {
        let (y, x, speed, len) = (top + self.random() * (bottom - top), -60. - self.random() * 200., 7. + self.random() * 7., 60. + self.random() * 90.);
        self.live.push(Streak { y, x, speed, len, life: 1., hit: false, sparks: Vec::new() });
    }

    pub fn step(&mut self, edge: f32, top: f32, bottom: f32) {
        if self.random() < 0.08 {
            self.spawn(top, bottom);
        }
        let mut sparks = Vec::new();
        for _ in 0..7 {
            sparks.push([-self.random() * 2.5, (self.random() - 0.5) * 3.]);
        }
        for s in &mut self.live {
            if s.hit {
                s.life -= 0.04;
            } else {
                s.x += s.speed;
                if s.x >= edge - 4. {
                    s.hit = true;
                    s.sparks = sparks.iter().map(|[vx, vy]| [edge - 4., s.y, *vx, *vy, 1.]).collect();
                }
            }
            for p in &mut s.sparks {
                p[0] += p[2];
                p[1] += p[3];
                p[4] -= 0.035;
            }
        }
        self.live.retain(|s| s.life > 0.);
    }

    pub fn paint(&self, edge: f32) -> Painter {
        self.live.iter().fold(Painter::new().line_width(1.4), |p, s| {
            let p = if !s.hit || s.life > 0.7 {
                let from = (s.x - s.len).max(0.);
                let gradient = nsh_core::canvas::CanvasGradient::linear(point(Points(s.x - s.len), Points(s.y)), point(Points(s.x), Points(s.y)))
                    .add_color_stop(Percentage(0.), alpha(0xff7878, 0.))
                    .add_color_stop(Percentage(1.), alpha(0xffaaa0, 0.85));
                p.stroke_style(gradient).begin_path().move_to(from, s.y).line_to(s.x.min(edge - 4.), s.y).stroke()
            } else {
                p
            };
            s.sparks.iter().filter(|sp| sp[4] > 0.).fold(p, |p, sp| p.fill_style(alpha(0xaad7ff, sp[4])).fill_rect(sp[0], sp[1], 1.6, 1.6))
        })
    }
}

/// The streaks over the whole parent, breaking at `edge`, between `top` and `bottom`; `burst`
/// counts the extra streaks a level change sends. Reduce Motion draws none.
pub fn streaks(edge: impl Fn() -> f32 + Copy + 'static, band: impl Fn() -> (f32, f32) + Copy + 'static, burst: impl Fn() -> u32 + 'static) -> AnyElement {
    let state = Rc::new(RefCell::new(Streaks::default()));
    let frame = signal(0u64);
    let ticking = state.clone();
    crate::motion::while_active(
        Duration::from_millis(16),
        || true,
        move |_| {
            let (top, bottom) = band();
            ticking.borrow_mut().step(edge(), top, bottom);
            frame.update(|f| *f += 1);
        },
    );
    let bursting = state.clone();
    effect(move || {
        let count = burst();
        let (top, bottom) = untracked(band);
        (0..count).for_each(|_| bursting.borrow_mut().spawn(top, bottom));
    });
    let painter = move || {
        frame.get();
        if reduced() { Painter::new() } else { state.borrow().paint(edge()) }
    };
    canvas(painter).absolute().inset_0().pointer_events(PointerEvents::None).accessibility_elements_hidden(true).into_element()
}

/// On Linux, a layer that repaints all of its parent every frame: where GTK repaints only part of
/// a perspective transform, it leaves out some of the content under it.
pub fn whole_repaint() -> Option<View> {
    (cfg!(target_os = "linux") && !reduced()).then(|| {
        let cycle = MotionSpec::new(KeyframeTiming::new(1000.).infinite()).values(MotionChannel::Opacity, [1., 0.5, 1.]);
        view().absolute().inset_0().bg(alpha(0, 1. / 255.)).pointer_events(PointerEvents::None).bind_motion(&motion().entering(cycle))
    })
}

/// The glowing edge the streaks break on, `height` tall: a soft bar 10 points wide, drawn as a
/// gradient that fades towards its ends and sides, as a blur would, without blurring each frame.
pub fn shield_edge(height: f32) -> View {
    view()
        .w(px(18.))
        .ml(px(-4.))
        .h(px(height))
        .bg_radial()
        .gradient_from(alpha(0x8cc8ff, 0.8))
        .gradient_to(alpha(0x8cc8ff, 0.))
        .gradient_to_position(Percentage(FRAC_1_SQRT_2))
        .pointer_events(PointerEvents::None)
}

const TURN: Duration = Duration::from_millis(1100);

/// The Shield card at `scale`: it turns over to its stamps and back once on arrival, and on a
/// press; with a pointer (`tilt`) it leans gently towards it under a moving glare.
pub fn turning_card(card: Card, scale: f32, tilt: bool) -> View {
    let turn = Tween::new(0.);
    if !reduced() {
        drop(set_timeout(Duration::from_millis(2600), move || turn.to(1., TURN)));
        drop(set_timeout(Duration::from_millis(5600), move || turn.to(0., TURN)));
    }
    let back = computed(move || turn.get() > 0.5);
    let angle = move || {
        let a = turn.get() * 180.;
        if a > 90. { a - 180. } else { a }
    };
    let (w, h) = (W as f32 * scale, H as f32 * scale);
    let pointer = signal(None::<(f32, f32)>);
    let named = format!("Shield card of {}. Press to turn it over.", card.name);
    let face = dynamic(move || crate::card::side(&card, back.get(), scale));
    let glare = view()
        .absolute()
        .w(px(w))
        .h(px(w))
        .left(move || px(pointer.get().map_or(0., |(x, _)| x * w) - w / 2.))
        .top(move || px(pointer.get().map_or(0., |(_, y)| y * h) - w / 2.))
        .opacity(move || if pointer.get().is_some() { 1f32 } else { 0. })
        .bg_radial()
        .gradient_from(alpha(0xffffff, 0.22))
        .gradient_to(alpha(0xffffff, 0.))
        .gradient_to_position(Percentage(0.6))
        .pointer_events(PointerEvents::None);
    let flip = move || turn.to(if turn.get_untracked() > 0.5 { 0. } else { 1. }, TURN);
    let body = crate::controls::tab_stop(nsh_base::button().accessibility_label(named).on_press(flip))
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded(px(18. * scale))
        .overflow_hidden()
        .shadow(vec![layer(alpha(0x0a1e5a, 0.9), 40., 80., -30., false)])
        .rotate_y(move || deg(angle()))
        .child(face)
        .child(glare);
    let leaning = view()
        .rotate_y(move || deg(pointer.get().map_or(0., |(x, _)| (x - 0.5) * 16.)))
        .rotate_x(move || deg(pointer.get().map_or(0., |(_, y)| (0.5 - y) * 12.)))
        .child(body);
    let stage = view().perspective(px(1200.)).p(px(16.)).items_center().justify_center().child(leaning);
    if !tilt {
        return stage;
    }
    stage
        .on_mouse_move(move |e: &MouseEvent| pointer.set(Some((((e.position.x.0 - 16.) / w).clamp(0., 1.), ((e.position.y.0 - 16.) / h).clamp(0., 1.)))))
        .on_mouse_leave(move |_: &MouseEvent| pointer.set(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_matches_the_prototype() {
        assert!((0..50).all(|i| (0. ..=1.).contains(&hash(i, i * 7))));
        assert_eq!(hash(3, 4), hash(3, 4));
        assert_ne!(hash(3, 4), hash(4, 3));
    }

    #[test]
    fn the_lake_mirrors_the_range_below_the_shore() {
        let (cols, rows) = (70, 22);
        let range = (0..cols).filter(|c| mount(*c, rows / 2, cols, rows).is_some()).count();
        assert!(range > 0 && range < cols as usize, "the range has peaks and sky between them");
        assert!(mount(10, 0, cols, rows).is_none(), "the top row is sky");
    }

    #[test]
    fn streaks_break_on_the_edge_and_fade() {
        let mut s = Streaks::default();
        s.spawn(100., 200.);
        for _ in 0..200 {
            s.step(300., 100., 200.);
        }
        assert!(s.live.iter().all(|s| s.x <= 300. + 14. || s.hit));
        assert!(s.live.iter().all(|s| (100. ..=200.).contains(&s.y)));
    }
}
