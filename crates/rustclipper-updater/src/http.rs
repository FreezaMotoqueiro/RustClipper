//! Acesso HTTP com destinos restritos à infraestrutura do GitHub.

use crate::error::{Error, Result};
use std::time::Duration;
use ureq::http::{Response, StatusCode, header};
use ureq::{Agent, Body};

const API_VERSION: &str = "2026-03-10";
const MAX_REDIRECTS: usize = 4;

/// Servidores usados. A versão publicada só conhece os oficiais.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub api: String,
    pub web: String,
    /// Origens que podem aparecer em um redirecionamento.
    origins: Vec<String>,
}

impl Endpoints {
    pub fn official() -> Self {
        Self {
            api: "https://api.github.com".into(),
            web: "https://github.com".into(),
            origins: [
                "https://github.com",
                "https://objects.githubusercontent.com",
                "https://release-assets.githubusercontent.com",
            ]
            .map(String::from)
            .to_vec(),
        }
    }

    #[cfg(any(test, feature = "test-server"))]
    pub fn local(base: &str) -> Self {
        Self { api: base.into(), web: base.into(), origins: vec![base.into()] }
    }

    pub fn current() -> Self {
        #[cfg(feature = "test-server")]
        if let Ok(base) = std::env::var("RUSTCLIPPER_TEST_UPDATE_SERVER") {
            return Self::local(&base);
        }
        Self::official()
    }

    /// Compara a origem inteira, para `github.com.exemplo.org` ou
    /// `github.com@exemplo.org` não passarem.
    pub fn allowed(&self, url: &str) -> bool {
        url.len() < 8192
            && !url.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control() || b == b'\\')
            && self.origins.iter().any(|o| url.strip_prefix(o.as_str()).is_some_and(|r| r.starts_with('/')))
    }

    fn secure(&self) -> bool {
        self.origins.iter().all(|o| o.starts_with("https://"))
    }
}

#[derive(Clone)]
pub struct Http {
    pub endpoints: Endpoints,
    agent: Agent,
}

fn failure(e: ureq::Error) -> Error {
    match e {
        ureq::Error::Io(e) => Error::Offline(e.to_string()),
        ureq::Error::BodyExceedsLimit(_) => Error::TooLarge,
        // Conexão, DNS, TLS e tempo esgotado: nada foi recebido.
        e => Error::Offline(e.to_string()),
    }
}

impl Http {
    pub fn new(endpoints: Endpoints) -> Self {
        use ureq::tls::{RootCerts, TlsConfig};
        let mut c = Agent::config_builder()
            .https_only(endpoints.secure())
            .http_status_as_error(false)
            // Cada destino é conferido antes de ser seguido.
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .user_agent(format!("RustClipper/{}", env!("CARGO_PKG_VERSION")))
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build());
        if !endpoints.secure() {
            c = c.proxy(None);
        }
        Self { endpoints, agent: c.build().into() }
    }

    /// Consulta à API. `Ok(None)` quando o ETag ainda vale.
    pub fn api(&self, path: &str, etag: Option<&str>, limit: u64) -> Result<Option<Answer>> {
        let mut r = self
            .agent
            .get(format!("{}{path}", self.endpoints.api))
            .config()
            .timeout_recv_body(Some(Duration::from_secs(30)))
            .build()
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION);
        if let Some(e) = etag {
            r = r.header(header::IF_NONE_MATCH, e);
        }
        let mut r = r.call().map_err(failure)?;
        if r.status() == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        status(&r)?;
        let etag = text(&r, "etag");
        let more = text(&r, "link").is_some_and(|l| l.contains("rel=\"next\""));
        let body = r.body_mut().with_config().limit(limit).read_to_vec().map_err(failure)?;
        Ok(Some(Answer { body, etag, more }))
    }

    /// Abre um arquivo publicado, seguindo só redirecionamentos permitidos.
    pub fn open(&self, url: &str, headers: &[(&str, &str)], body_time: Duration) -> Result<Response<Body>> {
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            if !self.endpoints.allowed(&url) {
                return Err(Error::Address(url));
            }
            let mut r = self.agent.get(&url).config().timeout_recv_body(Some(body_time)).build();
            for (k, v) in headers {
                r = r.header(*k, *v);
            }
            let r = r.call().map_err(failure)?;
            if !r.status().is_redirection() {
                return Ok(r);
            }
            url = text(&r, "location").ok_or(Error::Http(r.status().as_u16()))?;
        }
        Err(Error::Address("redirecionamentos demais".into()))
    }

    /// Arquivo pequeno, inteiro na memória.
    pub fn small(&self, url: &str, limit: u64) -> Result<Vec<u8>> {
        let mut r = self.open(url, &[], Duration::from_secs(30))?;
        status(&r)?;
        r.body_mut().with_config().limit(limit).read_to_vec().map_err(failure)
    }
}

pub struct Answer {
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub more: bool,
}

pub fn text(r: &Response<Body>, name: &str) -> Option<String> {
    r.headers().get(name)?.to_str().ok().map(String::from)
}

pub fn status(r: &Response<Body>) -> Result<()> {
    let s = r.status();
    if s.is_success() {
        return Ok(());
    }
    let number = |n: &str| text(r, n).and_then(|v| v.parse::<i64>().ok());
    if matches!(s.as_u16(), 403 | 429) {
        let now = crate::now();
        if let Some(secs) = number("retry-after") {
            return Err(Error::RateLimited(now + secs.clamp(1, 86_400)));
        }
        if number("x-ratelimit-remaining") == Some(0) || s.as_u16() == 429 {
            let reset = number("x-ratelimit-reset").unwrap_or(now + 3600);
            return Err(Error::RateLimited(reset.clamp(now + 60, now + 86_400)));
        }
    }
    Err(Error::Http(s.as_u16()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_official_origins_are_followed() {
        let e = Endpoints::official();
        assert!(e.allowed("https://github.com/o/r/releases/download/v1/a"));
        assert!(e.allowed("https://release-assets.githubusercontent.com/x?sig=1"));
        for bad in [
            "http://github.com/o/r",
            "https://github.com.exemplo.org/a",
            "https://github.com@exemplo.org/a",
            "https://exemplo.org/github.com/",
            "https://raw.githubusercontent.com/o/r/main/x",
            "https://github.com",
            "https://github.com/a b",
            "file:///etc/passwd",
        ] {
            assert!(!e.allowed(bad), "{bad}");
        }
    }
}
