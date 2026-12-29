//! Token generation, rotation and constant-time comparison for local requests.

use crate::core::{RecoverLock, vault::Result};
use std::sync::Mutex;
use zeroize::Zeroizing;

pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| "Windows 随机数生成失败")?;
    Ok(bytes)
}

pub fn generate_token() -> Result<String> {
    use std::fmt::Write;
    let mut token = String::with_capacity(64);
    for byte in random_bytes::<32>()? {
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

pub fn valid_token(token: &str) -> bool {
    (1..=1024).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

pub(super) struct Token(Mutex<Zeroizing<String>>);
impl Token {
    pub(super) fn new(value: String) -> Self {
        Self(Mutex::new(Zeroizing::new(value)))
    }

    pub(super) fn matches(&self, input: &str) -> bool {
        let token = self.0.lock().or_recover();
        let expected = token.as_bytes();
        let mut difference = input.len() ^ expected.len();
        for (i, &byte) in expected.iter().enumerate() {
            let actual = input.as_bytes().get(i).copied().unwrap_or(0);
            difference |= usize::from(std::hint::black_box(byte ^ actual));
        }
        difference == 0
    }

    pub(super) fn replace(&self, token: String) -> Result<()> {
        let token = Zeroizing::new(token);
        if !valid_token(&token) {
            return Err("无效的本机控制令牌".into());
        }
        *self.0.lock().or_recover() = token;
        Ok(())
    }
}
