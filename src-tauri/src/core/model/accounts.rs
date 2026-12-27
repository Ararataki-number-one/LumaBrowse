use super::library::Library;
use crate::accounts::MAX_ACCOUNTS;
use crate::accounts::PlatformAccount;
use crate::core::clock::now;
use crate::core::clock::now_ms;
use crate::core::vault::Result;

impl Library {
    pub fn save_account(
        &mut self,
        mut acc: PlatformAccount,
        keep_pw: bool,
        keep_totp: bool,
    ) -> Result<PlatformAccount> {
        if !acc.id.is_empty()
            && let Some(existing) = self.accounts.iter().find(|a| a.id == acc.id)
        {
            if keep_pw && acc.password.is_empty() {
                acc.password = existing.password.clone();
            }
            if keep_totp && acc.totp_secret.is_empty() {
                acc.totp_secret = existing.totp_secret.clone();
            }
        }
        acc.normalize()?;
        acc.updated = now();
        acc.updated_ms = now_ms();
        self.deleted_accounts.remove(&acc.id);
        if let Some(existing) = self.accounts.iter_mut().find(|a| a.id == acc.id) {
            *existing = acc.clone();
            return Ok(acc);
        }
        if self.accounts.len() >= MAX_ACCOUNTS {
            return Err(format!("最多保存 {MAX_ACCOUNTS} 个平台账号").into());
        }
        self.accounts.push(acc.clone());
        Ok(acc)
    }

    /// Atomic single-pass batch insert/upsert of platform accounts (validated before committing).
    pub fn batch_save_accounts(
        &mut self,
        inputs: Vec<PlatformAccount>,
    ) -> Result<Vec<PlatformAccount>> {
        if inputs.is_empty() {
            return Err("批量导入账号列表为空".into());
        }
        if inputs.len() > 500 {
            return Err("单次最多批量导入 500 条平台账号".into());
        }
        let ts = now();
        let ts_ms = now_ms();
        let mut staged = Vec::with_capacity(inputs.len());
        let mut existing_index: std::collections::HashMap<String, usize> = self
            .accounts
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();
        let mut new_count = 0usize;
        for (idx, mut acc) in inputs.into_iter().enumerate() {
            let is_existing = !acc.id.is_empty() && existing_index.contains_key(&acc.id);
            if !is_existing {
                new_count += 1;
            }
            acc.normalize()
                .map_err(|e| format!("第 {} 条账号格式无效：{}", idx + 1, e))?;
            acc.updated = ts;
            acc.updated_ms = ts_ms;
            staged.push(acc);
        }
        if self.accounts.len() + new_count > MAX_ACCOUNTS {
            return Err(format!("最多保存 {MAX_ACCOUNTS} 个平台账号").into());
        }
        for acc in &staged {
            self.deleted_accounts.remove(&acc.id);
            if let Some(&pos) = existing_index.get(&acc.id) {
                self.accounts[pos] = acc.clone();
            } else {
                let pos = self.accounts.len();
                existing_index.insert(acc.id.clone(), pos);
                self.accounts.push(acc.clone());
            }
        }
        Ok(staged)
    }

    pub fn delete_account(&mut self, id: &str) {
        let before = self.accounts.len();
        self.accounts.retain(|a| a.id != id);
        if self.accounts.len() < before && !id.trim().is_empty() {
            self.deleted_accounts.insert(id.to_owned(), now_ms());
            if self.deleted_accounts.len() > 5000 {
                // Prune oldest tombstone entries
                let mut by_age: Vec<(String, i64)> = self
                    .deleted_accounts
                    .iter()
                    .map(|(k, &v)| (k.clone(), v))
                    .collect();
                by_age.sort_by_key(|(_, ts)| *ts);
                for (k, _) in by_age.into_iter().take(500) {
                    self.deleted_accounts.remove(&k);
                }
            }
        }
    }
}
