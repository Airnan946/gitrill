use super::*;
use std::{net::IpAddr, time::Duration};
use ureq::{
    Agent,
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

#[derive(Debug)]
struct PublicOnly;
fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0 | 224..=255, ..] | [100, 64..=127, ..] | [192, 0, 0, _] | [198, 18 | 19, ..]
                )
        }
        IpAddr::V6(v) => {
            matches!(v.segments()[0], 0x2000..=0x3fff)
                && !matches!(v.segments(), [0x2001, 0 | 0xdb8, ..] | [0x2002, ..])
        }
    }
}
impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let addresses = DefaultResolver::default().resolve(uri, config, timeout)?;
        if addresses.iter().any(|a| !public(a.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(addresses)
    }
}
fn host(url: &str) -> Result<String> {
    let uri = url.parse::<Uri>().map_err(|_| INVALID)?;
    let auth = uri.authority().ok_or(INVALID)?.as_str();
    ensure(
        uri.scheme_str() == Some("https")
            && !auth.contains('@')
            && uri.port_u16().unwrap_or(443) == 443
            && !url.contains(['\\', '#'])
            && auth.len() <= 253,
    )?;
    Ok(auth.to_ascii_lowercase())
}
#[allow(deprecated)] // Select the same portable provider used by the signature verifier.
fn agent(download: bool) -> Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(rustls::crypto::ring::default_provider().into())
        .build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .proxy(None)
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(if download { 1800 } else { 20 })))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build();
    Agent::with_parts(config, DefaultConnector::new(), PublicOnly)
}
pub(crate) fn valid_proxy(value: &str) -> bool {
    let prefix = value.trim().trim_end_matches('/');
    prefix.len() <= 512 && !prefix.contains('?') && host(prefix).is_ok()
}
impl Client {
    fn routes(&self) -> Result<Vec<&str>> {
        match self.mode {
            UpdateRoute::GhProxy => Ok(vec!["https://gh-proxy.com"]),
            UpdateRoute::Github => Ok(vec![""]),
            // Only enable additional defaults after they pass the release path probes.
            UpdateRoute::Auto => Ok(vec!["", "https://gh-proxy.com"]),
            UpdateRoute::Custom => {
                let prefix = self.proxy.trim().trim_end_matches('/');
                if !valid_proxy(prefix) {
                    return Err("update-proxy-invalid");
                }
                Ok(vec![prefix])
            }
        }
    }
    pub(super) fn fetch<T>(
        &self,
        path: &str,
        large: bool,
        cancel: &AtomicBool,
        mut receive: impl FnMut(&mut dyn Read, String) -> Result<T>,
    ) -> Result<T> {
        let mut error = "update-offline";
        for prefix in self.routes()? {
            let mut url = format!("{URL}/releases/{path}");
            if !prefix.is_empty() {
                url = format!("{prefix}/{url}")
            }
            let source = host(&url)?;
            let agent = agent(large);
            for _ in 0..6 {
                if cancel.load(Ordering::Relaxed) {
                    return Err(CANCEL);
                }
                let h = host(&url)?;
                ensure(
                    h == source
                        || matches!(
                            h.as_str(),
                            "github.com"
                                | "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        ),
                )?;
                let Ok(mut response) = agent.get(&url).call() else {
                    error = "update-offline";
                    break;
                };
                match response.status().as_u16() {
                    200 => match receive(&mut response.body_mut().as_reader(), source.clone()) {
                        Ok(value) => return Ok(value),
                        Err(e @ (CANCEL | STORAGE)) => return Err(e),
                        Err(e) => {
                            error = e;
                            break;
                        }
                    },
                    301 | 302 | 303 | 307 | 308 => {
                        url = response
                            .headers()
                            .get("location")
                            .and_then(|h| h.to_str().ok())
                            .ok_or(INVALID)?
                            .to_owned();
                        error = INVALID;
                    }
                    429 | 403 => return Err("update-limited"),
                    404 => {
                        error = "update-missing";
                        break;
                    }
                    _ => {
                        error = "update-offline";
                        break;
                    }
                }
            }
        }
        Err(error)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_use_only_the_selected_routes() {
        let routes = |mode| Client {
            mode,
            proxy: String::new(),
        };
        let proxy = "https://gh-proxy.com";
        assert_eq!(routes(UpdateRoute::Auto).routes().unwrap(), ["", proxy]);
        assert_eq!(routes(UpdateRoute::Github).routes().unwrap(), [""]);
        assert_eq!(routes(UpdateRoute::GhProxy).routes().unwrap(), [proxy]);
    }

    #[test]
    fn routes_are_public_https_only() {
        for s in [
            "http://github.com",
            "https://x@y.test",
            "https://x.test:8080",
            "file:///tmp/a",
        ] {
            assert!(host(s).is_err())
        }
        for s in [
            "127.0.0.1",
            "::1",
            "::ffff:10.0.0.2",
            "fe80::1",
            "192.168.9.1",
            "169.254.1.1",
        ] {
            assert!(!public(s.parse().unwrap()))
        }
        assert!(public("1.1.1.1".parse().unwrap()));
    }
}
