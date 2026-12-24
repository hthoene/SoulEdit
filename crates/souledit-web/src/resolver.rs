//! Finds the addresses of a name and lets only public ones pass.

use std::net::IpAddr;
use std::sync::Arc;

use ureq::Error;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;

/// The connection goes to nothing but what this answers.
#[derive(Debug)]
pub struct Checked {
    /// Who finds the addresses.
    pub inner: Arc<dyn Resolver>,
    /// Which of them are for everybody.
    pub is_public: fn(IpAddr) -> bool,
}

impl Resolver for Checked {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        // One bad address spoils the name: no honest server has both kinds.
        match found.iter().find(|at| !(self.is_public)(at.ip())) {
            Some(at) => Err(Error::Other(
                format!(
                    "its name leads to {}, which is not a public address",
                    at.ip()
                )
                .into(),
            )),
            None => Ok(found),
        }
    }
}
