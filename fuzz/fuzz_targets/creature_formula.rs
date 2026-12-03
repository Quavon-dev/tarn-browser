// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use browser_core::formula::{Budget, Context, Env, Formula, LIMIT, MAX_NODES, Scope};
use libfuzzer_sys::fuzz_target;

const HOSTILE: [f64; 8] = [0., -0., 1., f64::MIN_POSITIVE / 2., 1e300, -1e300, f64::NAN, f64::INFINITY];

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else { return };
    let named: Vec<String> = ["open", "beat", "glide", "stroke", "hw", "fins"].map(String::from).to_vec();
    for context in [Context::Creature, Context::Entry, Context::Sample, Context::Strand, Context::Spine] {
        let own: &[&str] = if context == Context::Sample { &["x", "y", "r", "a"] } else { &[] };
        let scope = Scope { context, own, named: &named };
        let Ok(f) = Formula::parse(src, &scope) else { continue };
        assert!(f.nodes() <= MAX_NODES);
        assert!(!f.draws() || context == Context::Entry);
        let vars: Vec<f64> = scope.names().enumerate().map(|(i, _)| HOSTILE[data.get(i).map_or(i, |b| usize::from(*b)) % HOSTILE.len()]).collect();
        let mut i = 0;
        let mut draw = || {
            i += 1;
            HOSTILE[i % HOSTILE.len()]
        };
        let mut env = Env { vars: &vars, id: data.len() as u32, draw: Some(&mut draw) };
        let v = f.eval(&mut env, &mut Budget::new(MAX_NODES as u64)).expect("a formula fits its own size");
        assert!(v.is_finite() && v.abs() <= LIMIT);
        assert_eq!(f.eval(&mut env, &mut Budget::new(f.nodes() as u64 - 1)), None);
    }
});
