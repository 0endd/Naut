//! HTTPS client for Naut's own requests (updates and Secure DNS).
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// ureq defaults to rustls and panics on the first HTTPS request when only the
/// native-tls feature is compiled in. The provider must be selected explicitly.
pub fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_requests_fail_cleanly_instead_of_panicking() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        // Accept and hang up, so the handshake fails after the TLS provider runs.
        let job = std::thread::spawn(move || drop(server.accept()));
        let result = agent(Duration::from_secs(5))
            .get(&format!("https://127.0.0.1:{port}/"))
            .call();
        assert!(result.is_err());
        job.join().unwrap();
    }
}
