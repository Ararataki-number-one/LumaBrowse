pub const MAX_BATCH: usize = 100;
pub const MAX_CREATE_BATCH: usize = 500;
pub const MAX_PROFILES: usize = 3000;
pub const MAX_TAGS: usize = 8;
pub const MAX_TABS: usize = 32;
pub const KEEP_PROXY_SENTINEL: &str = "__LUMA_KEEP_PROXY__";
pub(crate) const SETTINGS_FORMAT: &str = "LumaBrowse/settings-v2";
pub(crate) const SETTINGS_FORMAT_V1: &str = "LumaBrowse/settings-v1";
pub(crate) const BACKUP_FORMAT: &str = "LumaBrowse/profile-backup-v2";
pub(crate) const BACKUP_FORMAT_V1: &str = "LumaBrowse/profile-backup-v1";
pub const BACKUP_LIMIT: usize = 32 * 1024 * 1024;

/// A repeated target must not turn one user operation into multiple writes.
pub(crate) fn valid_target_batch(ids: &[u32]) -> bool {
    let mut seen = std::collections::HashSet::new();
    (1..=MAX_BATCH).contains(&ids.len()) && ids.iter().all(|&id| id != 0 && seen.insert(id))
}

/// Stop deserializing as soon as the first extra item is encountered. Never
/// reserve space using an untrusted count or materialize the rest of a list.
pub(crate) fn bounded_vec<'de, D, T>(reader: D, limit: usize) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    struct Items<T>(usize, std::marker::PhantomData<T>);
    impl<'de, T: serde::Deserialize<'de>> serde::de::Visitor<'de> for Items<T> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "an array of at most {} entries", self.0)
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut out = Vec::new();
            while let Some(value) = seq.next_element()? {
                if out.len() == self.0 {
                    return Err(serde::de::Error::custom("too many entries"));
                }
                out.push(value);
            }
            Ok(out)
        }
    }
    reader.deserialize_seq(Items(limit, std::marker::PhantomData))
}
