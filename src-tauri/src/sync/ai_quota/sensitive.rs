use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroize;

// Protect temporary JSON copies, including early returns during validation.
#[derive(Clone, Serialize)]
#[serde(transparent)]
pub(in crate::sync) struct SensitiveJson(pub(super) Value);
impl std::ops::Deref for SensitiveJson {
    type Target = Value;
    fn deref(&self) -> &Value {
        &self.0
    }
}
impl Drop for SensitiveJson {
    fn drop(&mut self) {
        fn wipe(v: &mut Value) {
            match v {
                Value::String(s) => s.zeroize(),
                Value::Array(items) => items.iter_mut().for_each(wipe),
                Value::Object(obj) => obj.values_mut().for_each(wipe),
                _ => {}
            }
        }
        wipe(&mut self.0)
    }
}
