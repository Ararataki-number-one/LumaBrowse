//! Check the allocation cost of decoded JSON before creating the typed bundle.
//! Unknown fields and compact arrays of defaulted records count too.
use crate::core::limits::MAX_PROFILES;
use crate::sync::node::SyncResult;
use serde::{
    Deserialize,
    de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor},
};
use std::fmt;

// A 32-MiB byte limit alone permits millions of tiny defaulted records.
const MAX_DEPTH: usize = 64;
const MAX_ITEMS: usize = 131_072;
const MAX_NODES: usize = 4 * 1024 * 1024;
const MAX_CONTAINERS: usize = 512 * 1024;

#[derive(Deserialize)]
#[serde(field_identifier)]
enum Key {
    #[serde(rename = "environments")]
    Environments,
    #[serde(other)]
    Other,
}

struct Budget {
    nodes: usize,
    containers: usize,
}

struct Shape<'a> {
    remaining: &'a mut Budget,
    depth: usize,
    max_items: usize,
}

impl<'de> DeserializeSeed<'de> for Shape<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, input: D) -> Result<(), D::Error> {
        if self.depth > MAX_DEPTH || self.remaining.nodes == 0 {
            return Err(D::Error::custom("bundle structure limit"));
        }
        self.remaining.nodes -= 1;
        input.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Shape<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded JSON")
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<(), S::Error> {
        if self.remaining.containers == 0 {
            return Err(S::Error::custom("bundle container limit"));
        }
        self.remaining.containers -= 1;
        let mut count = 0;
        while seq
            .next_element_seed(Shape {
                remaining: self.remaining,
                depth: self.depth + 1,
                max_items: MAX_ITEMS,
            })?
            .is_some()
        {
            count += 1;
            if count > self.max_items {
                return Err(S::Error::custom("bundle array limit"));
            }
        }
        Ok(())
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        if self.remaining.containers == 0 {
            return Err(M::Error::custom("bundle container limit"));
        }
        self.remaining.containers -= 1;
        let mut count = 0;
        while let Some(key) = map.next_key::<Key>()? {
            count += 1;
            if count > MAX_ITEMS {
                return Err(M::Error::custom("bundle object limit"));
            }
            map.next_value_seed(Shape {
                remaining: self.remaining,
                depth: self.depth + 1,
                max_items: if self.depth == 0 && matches!(key, Key::Environments) {
                    MAX_PROFILES
                } else {
                    MAX_ITEMS
                },
            })?;
        }
        Ok(())
    }
}

pub(super) fn check(data: &[u8]) -> SyncResult<()> {
    let mut reader = serde_json::Deserializer::from_slice(data);
    let mut remaining = Budget {
        nodes: MAX_NODES,
        containers: MAX_CONTAINERS,
    };
    Shape {
        remaining: &mut remaining,
        depth: 0,
        max_items: MAX_ITEMS,
    }
    .deserialize(&mut reader)
    .and_then(|_| reader.end())
    .map_err(|_| ".lpenv JSON 格式无效、嵌套过深或条目过多".into())
}
