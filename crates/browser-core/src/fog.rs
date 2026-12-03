// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The ASCII cloud bank behind the start card, drawn by `backdrop`'s glyph layers.

pub(crate) const RAMP: &[u8] = b" .,:;i+*?%S";
/// Seconds per frame while the start page animates.
pub const FRAME: f32 = 0.12;

pub(crate) fn hash(x: i32, y: i32) -> f32 {
    let h = (x.wrapping_mul(374_761_393)).wrapping_add(y.wrapping_mul(668_265_263)) as u32;
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

fn noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (xf, yf) = (x - xi, y - yi);
    let (u, v) = (xf * xf * (3. - 2. * xf), yf * yf * (3. - 2. * yf));
    let (xi, yi) = (xi as i32, yi as i32);
    let (a, b, c, d) = (hash(xi, yi), hash(xi + 1, yi), hash(xi, yi + 1), hash(xi + 1, yi + 1));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

pub(crate) fn fbm(x: f32, y: f32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0., 0.5, 1., 0.);
    for _ in 0..5 {
        sum += amp * noise(x * freq, y * freq);
        norm += amp;
        freq *= 2.;
        amp *= 0.5;
    }
    sum / norm
}

/// Brightness `0..=1` of the cell at column `c`, row `r` of a `cols` × `rows` grid at `t`
/// seconds: two cloud banks, thickest at the sides, thinned around the centre so the start card
/// stays readable.
pub(crate) fn intensity(c: usize, r: usize, cols: usize, rows: usize, t: f32) -> f32 {
    let (x, y) = (c as f32 / cols.max(1) as f32, r as f32 / rows.max(1) as f32);
    let low = (-((y - 0.68) / 0.17).powi(2)).exp() * (0.45 + 0.9 * (x - 0.5).abs());
    let high = (-((y - 0.2) / 0.09).powi(2)).exp() * 0.35;
    let n = fbm(c as f32 * 0.028 + t * 0.04, r as f32 * 0.075 - t * 0.01);
    let centre = (((x - 0.5) / 0.3).powi(2) + ((y - 0.42) / 0.22).powi(2)).sqrt();
    ((n - 0.39).max(0.) * 3.6 * (low + high) * (0.25 + 0.75 * centre.min(1.))).min(1.)
}

pub(crate) fn shade(v: f32) -> u8 {
    match v {
        v if v < 0.1 => 0,
        v if v < 0.28 => 1,
        v if v < 0.45 => 2,
        v if v < 0.7 => 4,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_centre_stays_thinner_than_the_sides() {
        let mean = |cols: std::ops::Range<usize>| {
            let cells = (0..20).flat_map(|t| {
                let cols = cols.clone();
                (15..28).flat_map(move |r| cols.clone().map(move |c| intensity(c, r, 160, 50, t as f32 * 7.)))
            });
            let (sum, n) = cells.fold((0., 0.), |(s, n), v| (s + v, n + 1.));
            sum / n
        };
        assert!(mean(64..96) * 2. < mean(0..32) + mean(128..160));
    }
}
