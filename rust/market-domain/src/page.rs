//! A field of the wrong type, or JSON `null` for the page's `NaN`, reads as
//! absent, as the page's own checks treated it.

use serde_json::Value;

pub(crate) fn number(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

pub(crate) fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(String::from)
}

pub(crate) fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

pub(crate) fn object<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|o| o.is_object())
}

pub(crate) fn list<'a>(v: &'a Value, key: &str) -> Option<&'a [Value]> {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice)
}

pub(crate) fn numbers(v: &Value, key: &str) -> Vec<f64> {
    list(v, key)
        .unwrap_or_default()
        .iter()
        .map(|n| n.as_f64().unwrap_or(f64::NAN))
        .collect()
}

macro_rules! deserialize_by_reading {
    ($($ty:ty),+ $(,)?) => {$(
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(Self::read(&<serde_json::Value as serde::Deserialize>::deserialize(d)?))
            }
        }
    )+};
}
pub(crate) use deserialize_by_reading;
