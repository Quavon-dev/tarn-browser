// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

mod browser;
mod calendar;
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
mod ui;
mod webview;

use std::rc::Rc;

use tarn_nsh_shared::controls::{Density, set_density};
use tarn_nsh_shared::{icons, theme};

use nsh_core::prelude::{Owner, spawn};
use nsh_platform_linux as platform;
use nsh_platform_linux::{ComponentContext, Components, NativeComponent};

const APP_ID: &str = "de.quavon.tarn";

/// The id a second launch finds the running Tarn by. A portable Tarn's names its own data folder,
/// as on Windows, so it never hands its links to the installed Tarn or to another copy.
fn instance_id(portable: Option<&std::path::Path>) -> String {
    let Some(dir) = portable else { return APP_ID.to_owned() };
    format!("{APP_ID}.Portable{:016x}", engine::agent_socket::fnv(dir.as_os_str().as_encoded_bytes()))
}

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
    let code = platform::run_app(platform::AppSource::Rust(platform::Root::of::<ui::App>()), app_options());
    ui::VOICE.stop();
    code
}

fn app_options() -> platform::AppOptions {
    let root = data::root();
    tarn_webkit::host::set_spawn(|future| Owner::detached().run(|| drop(spawn(future))));
    let components = Components::default();
    components.register(webview::NAME, Rc::new(|context: ComponentContext| -> Box<dyn NativeComponent> { Box::new(webview::TarnWebView::new(context)) }));
    components.register(webview::browse::SLOT, Rc::new(|_: ComponentContext| -> Box<dyn NativeComponent> { Box::<webview::Slot>::default() }));
    components.register(
        extensions::popup::NAME,
        Rc::new(|context: ComponentContext| -> Box<dyn NativeComponent> { Box::new(extensions::popup::Popup::new(context)) }),
    );
    platform::AppOptions {
        title: "Tarn".to_owned(),
        app_id: instance_id(browser_core::portable_dir().filter(|_| std::env::var_os("TARN_DATA_DIR").is_none()).as_deref()),
        size: (1280, 800),
        components,
        data_dir: Some(root.join("nsh")),
        single_instance: std::env::var_os("TARN_DATA_DIR").is_none(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portable_tarn_answers_on_an_id_of_its_own_folder() {
        let (one, two) = (instance_id(Some(std::path::Path::new("/a/Data"))), instance_id(Some(std::path::Path::new("/b/Data"))));
        assert_eq!(instance_id(None), APP_ID);
        assert_ne!(one, two);
        assert_eq!(one, "de.quavon.tarn.Portable1f490b3d3d88db46", "every build names a folder alike");
        assert!([one, two].iter().all(|id| gio::Application::id_is_valid(id)));
    }
}
