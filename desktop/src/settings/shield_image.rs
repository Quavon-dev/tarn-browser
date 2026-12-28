// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Shield card as a picture, for the system's share menu or the Downloads folder. It is drawn
//! on this device and sent nowhere by Tarn.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use browser_core::shield_card::{Card, W, export_path, front_svg, read};
use browser_core::text::bounded_title;
use rune::Tx;

use crate::state::{State, now};

const INTER: &[u8] = include_bytes!("../../../vendor/rune/crates/rune-text/assets/Inter-SemiBold.ttf");
/// The faces the card asks for, where the system has them.
const FACES: [&str; 3] = ["/System/Library/Fonts/HelveticaNeue.ttc", r"C:\Windows\Fonts\arial.ttf", r"C:\Windows\Fonts\arialbd.ttf"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Share,
    Save,
}

pub type Drawn = (Goal, Receiver<Result<PathBuf, String>>);

/// A drawing of the card at `times` its size.
pub fn raster(svg: &str, times: u32) -> Option<(u32, u32, Vec<u8>)> {
    raster_with(svg, times, &[])
}

/// `raster` for a drawing that asks for the font files `faces` too, where the system has them.
pub fn raster_with(svg: &str, times: u32, faces: &[&str]) -> Option<(u32, u32, Vec<u8>)> {
    let options = rune::SvgRasterOptions::new(W * times).font_bytes(INTER).fallback_family("Inter");
    let options = FACES.iter().chain(faces).filter_map(|f| std::fs::read(f).ok()).fold(options, |o, face| o.font_bytes(face));
    rune::svg_rgba_with_options(svg.as_bytes(), &options).ok()
}

/// The card's front as a PNG at four times its size.
fn png(card: &Card) -> Option<Vec<u8>> {
    let (w, h, rgba) = raster(&front_svg(card, true), 4)?;
    rune::encode_png_rgba8(w, h, &rgba).ok()
}

fn write(card: &Card, goal: Goal) -> Result<PathBuf, String> {
    let bytes = png(card).ok_or("Could not draw the image.")?;
    let name = engine::downloads::sanitize_filename(&format!("Tarn Shield {}.png", card.name));
    let written = match goal {
        Goal::Share => export_path(&name).and_then(|path| std::fs::write(&path, bytes).map(|()| path)),
        Goal::Save => {
            let dir = engine::downloads::default_folder().ok_or(std::io::ErrorKind::NotFound.into());
            dir.and_then(|dir| browser_core::capture::save_new(&dir, &name, &bytes))
        }
    };
    written.map_err(|e| format!("Could not save the image: {e}."))
}

impl State {
    /// The shown profile's Shield card.
    pub fn shield_card(&self) -> Option<Card> {
        let (private, id) = self.model.profile()?;
        let store = self.core.store(private);
        read(store, id, private, bounded_title(&store.profile(id).ok()?.name), now())
    }

    /// Draws the card off the main thread; nothing of a private space is ever written.
    pub fn send_shield_card(&mut self, goal: Goal) {
        if self.model.private() || self.tools.card.is_some() {
            return;
        }
        let Some(card) = self.shield_card() else { return };
        let (send, answer) = channel();
        let wake = self.engine.waker.clone();
        std::thread::spawn(move || {
            send.send(write(&card, goal)).ok();
            if let Some(wake) = wake {
                wake();
            }
        });
        self.tools.card = Some((goal, answer));
    }

    /// Settings takes the answer while it is open, as the button is there.
    pub fn poll_shield_card(&mut self, tx: &mut Tx) {
        if self.settings_open() && !self.in_settings && self.at == self.front {
            return;
        }
        let Some((goal, answer)) = &self.tools.card else { return };
        let (goal, written) = match answer.try_recv() {
            Ok(written) => (*goal, written),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (*goal, Err("Could not draw the image.".into())),
        };
        self.tools.card = None;
        match (goal, written) {
            (_, Err(e)) => self.show_toast(e),
            (Goal::Save, Ok(path)) => self.offer("Shield card saved to Downloads", "Show", move |_, _| crate::native::reveal_in_finder(&path)),
            (Goal::Share, Ok(path)) => tx.share(rune::Share::new().file(path), "share-shield-card", |s: &mut State, result, _| {
                if let Err(e) = result {
                    s.show_toast(format!("Sharing did not work: {e}"));
                }
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_shows_the_profile_and_a_private_space_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        let card = s.shield_card().unwrap();
        let drawn = png(&card).unwrap();
        let (w, h, _) = rune::image::png_rgba_bytes(&drawn).unwrap();
        assert_eq!((w, h), (W * 4, browser_core::shield_card::H * 4));
        assert_ne!(png(&Card { name: "Someone else".into(), ..card }).unwrap(), drawn, "the words are drawn too");
        s.private_space();
        assert!(s.model.private());
        s.send_shield_card(Goal::Save);
        assert!(s.tools.card.is_none());
    }
}
