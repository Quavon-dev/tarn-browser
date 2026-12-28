// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one way the shell itself fetches a theme or an extension from GitHub: HTTPS only, no proxy,
//! credentials or cookies, a fixed `User-Agent`, and every redirect judged by `browser_core::github`
//! before it is followed.

use std::sync::Arc;
use std::time::Duration;

use browser_core::github::{CONNECT_TIMEOUT_SECS, FetchError, Hop, Reply, TIMEOUT_SECS, USER_AGENT};
use ureq::tls::{RootCerts, TlsConfig};
use url::Url;

pub struct Net(ureq::Agent);

impl Net {
    pub fn new() -> Net {
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .user_agent(USER_AGENT)
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(CONNECT_TIMEOUT_SECS)))
            .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
            .build();
        Net(agent.into())
    }
}

impl Hop for Net {
    fn request(&self, url: &Url, max: u64) -> Result<Reply, FetchError> {
        let failed = |e: ureq::Error| FetchError::Failed(e.to_string());
        let mut response = self.0.get(url.as_str()).call().map_err(failed)?;
        let status = response.status().as_u16();
        let location = response.headers().get("location").and_then(|l| l.to_str().ok()).map(str::to_owned);
        let body = if status == 200 { response.body_mut().with_config().limit(max).read_to_vec().map_err(failed)? } else { Vec::new() };
        Ok(Reply { status, location, body })
    }
}

#[cfg(test)]
mod tests {
    use browser_core::github::Fetch;

    use super::*;

    #[test]
    fn a_host_outside_the_list_is_refused_before_any_request() {
        assert!(matches!(Net::new().get("https://evil.test/x", 10), Err(FetchError::Refused(_))));
    }
}
