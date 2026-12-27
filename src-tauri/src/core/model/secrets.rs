use super::library::Library;
use crate::core::vault::Result;
use crate::network::address::proxy_has_auth;

impl Library {
    pub fn map_secrets(
        &mut self,
        proxy_fn: impl Fn(&str) -> Result<String>,
        secret_fn: impl Fn(&str) -> Result<String>,
    ) -> Result<()> {
        for p in &mut self.profiles {
            p.config.proxy = proxy_fn(&p.config.proxy)?;
        }
        for r in &mut self.routes {
            r.address = proxy_fn(&r.address)?;
        }
        for acc in &mut self.accounts {
            acc.password = secret_fn(&acc.password)?;
            acc.totp_secret = secret_fn(&acc.totp_secret)?;
        }
        self.prefs.quick.proxy = proxy_fn(&self.prefs.quick.proxy)?;
        self.prefs.api_token = secret_fn(&self.prefs.api_token)?;
        Ok(())
    }

    pub fn encrypted_proxy_count(&self) -> usize {
        self.profiles
            .iter()
            .filter(|p| proxy_has_auth(&p.config.proxy))
            .count()
            + self
                .routes
                .iter()
                .filter(|r| proxy_has_auth(&r.address))
                .count()
    }

    pub fn encrypted_account_count(&self) -> usize {
        self.accounts
            .iter()
            .filter(|a| !a.password.is_empty() || !a.totp_secret.is_empty())
            .count()
    }
}
