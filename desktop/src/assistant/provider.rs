// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who answers a question: the provider chosen in Settings › AI, run off the shell's thread.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ai::local::Model;
use browser_core::assistant::NOT_CONNECTED;
use browser_core::assistant::settings::{self, Provider};

/// One answer: the request, whether an on-device model may take it, the stop flag, then who
/// answers and the text as it comes. Blocks until it ends.
pub type Answer = Box<dyn FnOnce(&ai::Request, bool, &AtomicBool, &mut dyn FnMut(&str), &mut dyn FnMut(&str)) -> Result<(), ai::AiError> + Send>;

/// The chosen provider. An API's key is read from the platform's secret store only at the moment
/// of a send; without one nothing is sent. `asked` marks a question the user sent, the only work
/// a CLI with all access may do (S17).
pub fn provider(store: &store::Store, asked: bool) -> Answer {
    let transport: Arc<dyn ai::Transport> = Arc::new(ai::UreqTransport);
    match settings::provider(store) {
        api @ (Provider::ClaudeApi | Provider::OpenAiApi) => {
            let (model, account) = (settings::model_id(store, api), api.key_account().unwrap_or_default());
            Box::new(move |req, on_device, cancel, named, on_text| {
                let token = ai::secrets::load_token(&crate::own::Keyring, account)?.ok_or_else(|| ai::AiError::Unavailable(NOT_CONNECTED.into()))?;
                let cloud: Box<dyn ai::Provider> = match api {
                    Provider::OpenAiApi => Box::new(ai::OpenAiApi::new(token, model, transport)),
                    _ => Box::new(ai::ClaudeApi::new(token, model, transport)),
                };
                ai::local::answer(Model::Cloud(cloud.as_ref(), api.name()), on_device_model(), on_device, req, cancel, named, on_text)
            })
        }
        cli @ (Provider::ClaudeCli | Provider::CodexCli) => {
            let (path, model, all_access) = settings::cli_run(store, cli, asked);
            let kind = if cli == Provider::CodexCli { ai::CliKind::Codex } else { ai::CliKind::Claude };
            Box::new(move |req, on_device, cancel, named, on_text| {
                let runner: Box<dyn ai::Provider> = match path {
                    Some(path) => Box::new(ai::Cli::new(kind, path.into(), model, all_access)),
                    None => Box::new(ai::provider::Unavailable(settings::NO_CLI.into())),
                };
                ai::local::answer(Model::Cloud(runner.as_ref(), cli.name()), on_device_model(), on_device, req, cancel, named, on_text)
            })
        }
        Provider::Ollama => {
            let name = settings::ollama_model(store);
            let label = format!("{} ({name})", Provider::Ollama.name());
            let model = ai::Ollama::new(name, transport);
            Box::new(move |req, on_device, cancel, named, on_text| {
                ai::local::answer(Model::Local(&model, &label), None, on_device, req, cancel, named, on_text)
            })
        }
    }
}

#[cfg(all(target_os = "macos", feature = "foundation-models"))]
fn on_device_model() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
    Some((&engine::foundation_models::FoundationModel, settings::ON_DEVICE))
}

#[cfg(not(all(target_os = "macos", feature = "foundation-models")))]
fn on_device_model() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
    None
}

/// What to set up before a question can be sent, when that is why an answer failed.
pub fn setup_notice(message: &str) -> Option<&'static str> {
    match message {
        m if m == NOT_CONNECTED => Some("Connect your API key, or choose Ollama on this computer, to send."),
        m if m == settings::NO_CLI => Some("Enter the full path of your CLI to send."),
        m if m == ai::cli::NO_HELPER => Some("This build of Tarn cannot run a CLI. Choose an API or Ollama to send."),
        _ => None,
    }
}
