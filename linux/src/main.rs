// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod browser;
mod controls;
mod data;
mod desktop;
mod extensions;
mod fetch;
mod filter_updates;
mod input;
mod memory;
mod shortcuts;
mod snapshot;
mod speech;
mod ui;
mod webview;

use std::rc::Rc;

use tarn_nsh_shared::controls::{Density, set_density};
use tarn_nsh_shared::{icons, theme};

use nsh_platform_linux as platform;
use nsh_platform_linux::{ComponentContext, Components, NativeComponent};

const APP_ID: &str = "de.quavon.tarn";

fn main() -> impl std::process::Termination {
    engine::startup::mark("main");
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = browser_core::agent::cli::main(&args, &data::root()) {
        std::process::exit(code);
    }
    if args.get(1).map(String::as_str) == Some("--mcp") {
        let relayed = engine::agent_socket::relay(&data::root(), browser_core::agent::NOT_RUNNING);
        std::process::exit(relayed.map_or_else(
            |e| {
                eprintln!("tarn: {e}");
                1
            },
            |()| 0,
        ));
    }
    set_density(Density::Desktop);
    let root = data::root();
    if let Err(e) = webview::session::create_private_dir(&root) {
        eprintln!("tarn: cannot create {}: {e}", root.display());
    }
    let components = Components::default();
    components.register(webview::NAME, Rc::new(|context: ComponentContext| -> Box<dyn NativeComponent> { Box::new(webview::TarnWebView::new(context)) }));
    components.register(
        extensions::popup::NAME,
        Rc::new(|context: ComponentContext| -> Box<dyn NativeComponent> { Box::new(extensions::popup::Popup::new(context)) }),
    );
    let code = platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<ui::App>()),
        platform::AppOptions {
            title: "Tarn".to_owned(),
            app_id: APP_ID.to_owned(),
            size: (1280, 800),
            components,
            data_dir: Some(root.join("nsh")),
            single_instance: std::env::var_os("TARN_DATA_DIR").is_none(),
            ..Default::default()
        },
    );
    speech::stop();
    code
}
