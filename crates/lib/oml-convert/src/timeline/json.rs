//! Bound the entire input including opaque metadata and reject duplicate
//! members before interpreting any timeline or Blender report fields.
use anyhow::{Result, ensure};
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

struct Budget<'a> {
    depth: u8,
    left: &'a mut usize,
}
impl Budget<'_> {
    fn child(&mut self) -> Budget<'_> {
        Budget {
            depth: self.depth + 1,
            left: self.left,
        }
    }
    fn count<E: de::Error>(&mut self) -> Result<(), E> {
        if self.depth > 64 || *self.left == 0 {
            return Err(E::custom("Excessive structure"));
        }
        *self.left -= 1;
        Ok(())
    }
}
impl<'de> DeserializeSeed<'de> for Budget<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(mut self, d: D) -> Result<Value, D::Error> {
        self.count()?;
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Budget<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a bounded JSON value")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("Invalid number"))
    }
    fn visit_map<M: MapAccess<'de>>(mut self, mut input: M) -> Result<Value, M::Error> {
        let mut map = Map::new();
        while let Some(key) = input.next_key::<String>()? {
            self.child().count()?;
            if map.contains_key(&key) {
                return Err(de::Error::custom("Duplicate member"));
            }
            map.insert(key, input.next_value_seed(self.child())?);
        }
        Ok(Value::Object(map))
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut input: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(v) = input.next_element_seed(self.child())? {
            values.push(v);
        }
        Ok(Value::Array(values))
    }
}

pub(super) fn parse(raw: &[u8]) -> Result<Value> {
    // serde_json validates the grammar but its numeric visitor sees only the
    // converted value, so check numeric token lengths before parsing.
    let (mut quoted, mut escaped, mut digits) = (false, false, 0);
    for &b in raw {
        if escaped {
            escaped = false;
        } else if quoted && b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            quoted = !quoted;
            digits = 0;
        } else if !quoted && (b.is_ascii_digit() || b"eE+-.".contains(&b)) {
            digits += 1;
            ensure!(digits <= 128, "Excessive numeric precision");
        } else {
            digits = 0;
        }
    }
    let mut reader = serde_json::Deserializer::from_slice(raw);
    let value = Budget {
        depth: 1,
        left: &mut 250_000,
    }
    .deserialize(&mut reader);
    value
        .and_then(|v| reader.end().map(|()| v))
        .map_err(|_| anyhow::anyhow!("Invalid or excessive JSON"))
}
