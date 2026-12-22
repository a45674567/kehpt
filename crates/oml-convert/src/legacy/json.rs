//! Legacy metadata contains strings, arrays and objects only. Reject
//! duplicate keys at every level, including inside the reserved edit field.
use anyhow::Result;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

struct Checked(Value);
struct Strict;

impl<'de> Deserialize<'de> for Checked {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Strict)
    }
}
impl<'de> Visitor<'de> for Strict {
    type Value = Checked;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a string, object or array")
    }
    fn visit_str<E: de::Error>(self, text: &str) -> Result<Checked, E> {
        if text.bytes().any(|b| b < 32 || b == 127)
            || !text.chars().any(|c| !c.is_whitespace() && c != '\u{feff}')
        {
            return Err(E::custom("Blank or control character in legacy string"));
        }
        Ok(Checked(Value::String(text.to_owned())))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Checked, A::Error> {
        let mut values = Vec::new();
        while let Some(Checked(v)) = seq.next_element()? {
            values.push(v);
        }
        if values.is_empty() {
            return Err(de::Error::custom("Empty legacy list"));
        }
        Ok(Checked(Value::Array(values)))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Checked, M::Error> {
        let mut object = Map::new();
        while let Some((key, Checked(v))) = map.next_entry::<String, Checked>()? {
            if key.bytes().any(|b| b < 32 || b == 127) || object.insert(key, v).is_some() {
                return Err(de::Error::custom("Invalid or duplicate legacy key"));
            }
        }
        Ok(Checked(Value::Object(object)))
    }
}

pub(super) fn parse(raw: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice::<Checked>(raw)?.0)
}
