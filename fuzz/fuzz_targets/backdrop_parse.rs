// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use browser_core::backdrop::{self, Input, Kind, MAX_COLORS, MAX_LAYERS, MAX_PRIMS, Rect};
use browser_core::backdrop_file::{BackdropError, MAX_BACKDROP_BYTES, parse};
use browser_core::creature::{self, Creature};
use browser_core::formula::{Budget, Env, LIMIT};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(css) = std::str::from_utf8(data) else { return };
    match parse(css) {
        Ok(p) => {
            assert!(p.scene.layers.len() <= MAX_LAYERS && p.scene.layers.iter().all(|l| l.colors.len() <= MAX_COLORS));
            assert!([&p.name, &p.author, &p.version].iter().all(|t| t.chars().count() <= 64));
            let creatures: Vec<&Creature> = p.scene.layers.iter().filter_map(|l| if let Kind::Creature(c) = &l.kind { Some(&**c) } else { None }).collect();
            assert!(creatures.len() <= creature::MAX_CREATURE_LAYERS);
            for c in creatures {
                check(c);
            }
            let input = Input { pointer: Some((300., 200.)), click: Some(((310., 210.), 0.3)) };
            let prims = backdrop::frame(&p.scene, (640., 400.), Rect::new(170., 150., 300., 80.), 2.5, &input);
            assert!(prims.len() <= MAX_PRIMS + 1);
        }
        Err(BackdropError::TooLarge) => assert!(css.len() > MAX_BACKDROP_BYTES),
        Err(BackdropError::NoBackdrop | BackdropError::TooManyLayers) => {}
    }
});

fn check(c: &Creature) {
    assert!(c.named.len() <= creature::MAX_NAMED && c.modes.len() <= creature::MAX_MODES);
    assert!(c.parts.len() <= creature::MAX_PARTS && c.parts.iter().filter(|p| p.area.is_some()).count() <= creature::MAX_AREA_PARTS);
    assert!(c.sample_cost <= creature::MAX_SAMPLE_NODES);
    assert!(c.parts.iter().filter_map(|p| p.area.as_ref()).all(|a| a.zones.len() <= creature::MAX_ZONES && a.named.len() <= creature::MAX_PART_NAMED));
    let total: usize = c.named.iter().map(|(_, f)| f.nodes()).sum();
    assert!(total <= creature::MAX_CREATURE_NODES);
    let vars = [f64::NAN; 64];
    let mut budget = Budget::new(creature::MAX_CREATURE_NODES as u64);
    for (_, f) in &c.named {
        let v = f.eval(&mut Env { vars: &vars, id: 1, draw: None }, &mut budget).expect("within the creature's total");
        assert!(v.is_finite() && v.abs() <= LIMIT);
    }
}
