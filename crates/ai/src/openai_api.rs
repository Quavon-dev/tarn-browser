// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::json;

use crate::claude_api::ApiToken;
use crate::error::AiError;
use crate::provider::{self, Provider, Request};
use crate::transport::Transport;

const URL: &str = "https://api.openai.com/v1/responses";
pub const DEFAULT_MODEL: &str = "gpt-6.2-astra";
const MAX_OUTPUT_TOKENS: u32 = 16_000;

/// OpenAI's Responses API, asked to store nothing; the request names no tools, so the model gets
/// none (S2).
#[derive(Debug)]
pub struct OpenAiApi {
    key: ApiToken,
    model: String,
    url: String,
    transport: Arc<dyn Transport>,
}

impl OpenAiApi {
    pub fn new(key: ApiToken, model: Option<String>, transport: Arc<dyn Transport>) -> Self {
        Self { key, model: model.unwrap_or_else(|| DEFAULT_MODEL.into()), url: URL.into(), transport }
    }
}

fn message(v: &serde_json::Value) -> String {
    v.as_str().unwrap_or("stream error").chars().filter(|c| !c.is_control()).take(300).collect()
}

impl Provider for OpenAiApi {
    fn stream(&self, req: &Request, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<(), AiError> {
        let body = json!({
            "model": self.model,
            "instructions": req.system,
            "input": [{ "role": "user", "content": req.user_message() }],
            "max_output_tokens": MAX_OUTPUT_TOKENS,
            "store": false,
            "stream": true,
        });
        let auth = format!("Bearer {}", self.key.expose());
        let reader = provider::post_json(&*self.transport, &self.url, &[("authorization", &auth)], &body, cancel)?;
        provider::for_each_line(reader, cancel, |line| {
            let Some(data) = line.strip_prefix("data:") else {
                return Ok(false);
            };
            let v: serde_json::Value = serde_json::from_str(data.trim()).map_err(|e| AiError::Protocol(e.to_string()))?;
            match v["type"].as_str() {
                Some("response.output_text.delta") => {
                    if let Some(text) = v["delta"].as_str() {
                        on_text(text);
                    }
                    Ok(false)
                }
                Some("response.refusal.delta" | "response.refusal.done") => Err(AiError::Refused),
                Some("response.incomplete") if v["response"]["incomplete_details"]["reason"] == "content_filter" => Err(AiError::Refused),
                Some("response.completed" | "response.incomplete") => Ok(true),
                Some("response.failed") => Err(AiError::Protocol(message(&v["response"]["error"]["message"]))),
                Some("error") => Err(AiError::Protocol(message(&v["message"]))),
                _ => Ok(false),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_context::PageContext;
    use crate::provider::test_server::serve;
    use crate::transport::UreqTransport;

    const SECRET: &str = "sk-proj-TESTSECRET-0123456789";

    fn api(url: String) -> OpenAiApi {
        OpenAiApi { url, ..OpenAiApi::new(ApiToken::new(SECRET.into()), None, Arc::new(UreqTransport)) }
    }

    fn req() -> Request {
        Request { system: "sys".into(), page: Some(PageContext::new("https://a.test/x?q=1", "T", "body")), question: "q".into() }
    }

    #[test]
    fn streams_text_and_asks_openai_to_store_nothing() {
        let body = concat!(
            "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{}}\n\n",
            "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi \"}\n\n",
            "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"there\"}\n\n",
            "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{}}\n\n",
        );
        let (base, rx) = serve("200 OK", body);
        let mut out = String::new();
        api(format!("{base}/v1/responses")).stream(&req(), &AtomicBool::new(false), &mut |t| out.push_str(t)).unwrap();
        assert_eq!(out, "Hi there");
        let raw = rx.recv().unwrap();
        let lower = raw.to_ascii_lowercase();
        assert!(lower.contains(&format!("authorization: bearer {}", SECRET.to_ascii_lowercase())));
        let json: serde_json::Value = serde_json::from_str(&raw[raw.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(json["store"], false);
        assert_eq!(json["stream"], true);
        assert_eq!(json["model"], DEFAULT_MODEL);
        assert_eq!(json["instructions"], "sys");
        assert!(json.get("tools").is_none() && json.get("tool_choice").is_none() && json.get("previous_response_id").is_none());
        assert!(!raw.contains("q=1"));
    }

    #[test]
    fn reports_refusal_failure_and_errors() {
        let (base, _) = serve("200 OK", "data: {\"type\":\"response.refusal.delta\",\"delta\":\"No\"}\n\n");
        assert!(matches!(api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}), Err(AiError::Refused)));
        let (base, _) = serve("200 OK", "data: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"content_filter\"}}}\n\n");
        assert!(matches!(api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}), Err(AiError::Refused)));
        let (base, _) =
            serve("200 OK", "data: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n");
        assert!(api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}).is_ok(), "a long answer cut at its limit keeps what came");

        let (base, _) =
            serve("200 OK", "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"server_error\",\"message\":\"went\\u0007 wrong\"}}}\n\n");
        let e = api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(matches!(e, AiError::Protocol(ref m) if m == "went wrong"));

        let (base, _) = serve("200 OK", "data: {\"type\":\"error\",\"code\":\"rate_limit\",\"message\":\"slow down\"}\n\n");
        let e = api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(matches!(e, AiError::Protocol(ref m) if m == "slow down"));

        let (base, _) = serve("401 Unauthorized", "{\"error\":{\"message\":\"Incorrect API key provided\",\"type\":\"invalid_request_error\"}}");
        let e = api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(matches!(e, AiError::Status(401, ref m) if m == "Incorrect API key provided"));

        let (base, _) = serve("200 OK", "data: {\"type\":\"response.output_text.delta\",\"delta\":\"cut\"}\n\n");
        assert!(matches!(api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}), Err(AiError::Protocol(_))), "a stream without its end fails");
    }

    #[test]
    fn does_not_follow_redirects() {
        let (base, _) = serve("307 Temporary Redirect\r\nLocation: https://evil.test/", "");
        assert!(matches!(api(base).stream(&req(), &AtomicBool::new(false), &mut |_| {}), Err(AiError::Status(307, _))));
    }

    #[test]
    fn only_the_openai_host() {
        #[derive(Debug)]
        struct Unreachable;
        impl Transport for Unreachable {
            fn post<'a>(&self, _: &str, _: &[(&str, &str)], _: &[u8], _: u64, _: &'a AtomicBool) -> Result<crate::transport::Response<'a>, AiError> {
                panic!("the key reached the transport");
            }
        }
        let api = OpenAiApi { url: "https://evil.test/v1/responses".into(), ..OpenAiApi::new(ApiToken::new(SECRET.into()), None, Arc::new(Unreachable)) };
        assert!(matches!(api.stream(&req(), &AtomicBool::new(false), &mut |_| {}), Err(AiError::Network(_))));
        assert_eq!(OpenAiApi::new(ApiToken::new(String::new()), None, Arc::new(UreqTransport)).url, "https://api.openai.com/v1/responses");
        assert!(!format!("{:#?}", OpenAiApi::new(ApiToken::new(SECRET.into()), None, Arc::new(UreqTransport))).contains("TESTSECRET"));
    }
}
