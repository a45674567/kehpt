//! Display-referred master and channel curves. Clamp the tails and keep each
//! segment within its endpoints, including curves with deliberate reversals.
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;

const CHANNELS: [&str; 4] = ["rgb", "red", "green", "blue"];
type Points = Vec<[u8; 2]>;

pub fn tables(value: &Value) -> Result<[[u8; 256]; 3]> {
    let curves: BTreeMap<String, Points> = serde_json::from_value(value.clone())
        .context("Expected RGB point curves with integer pairs from 0 to 255")?;
    ensure!(!curves.is_empty(), "Empty point curves");
    let identity = std::array::from_fn(|i| i as u8);
    let mut maps = [identity; 4];
    for (name, points) in curves {
        let channel = CHANNELS
            .iter()
            .position(|k| *k == name)
            .context("Unknown curve channel")?;
        maps[channel] = kehpt_render::points::interpolate(&points)
            .context("Use 2–256 curve points with strictly increasing inputs")?;
    }
    Ok(std::array::from_fn(|c| {
        maps[0].map(|v| maps[c + 1][v as usize])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn anchors_clipping_channel_order_and_no_overshoot() {
        let table =
            tables(&json!({"rgb":[[10,20],[120,200],[180,200],[240,60]],"red":[[0,255],[255,0]]}))
                .unwrap();
        assert_eq!(table[0][120], 55);
        assert_eq!(table[1][0], 20);
        assert_eq!(table[2][255], 60);
        assert!(table[1][..120].is_sorted());
        assert!(table[1][120..=180].iter().all(|v| *v == 200));
        assert!(table[2][180..].windows(2).all(|p| p[0] >= p[1]));
        let identity = tables(&json!({"rgb":[[0,0],[100,100],[255,255]]})).unwrap();
        assert_eq!(identity[0], std::array::from_fn(|i| i as u8));
    }
    #[test]
    fn reject_malformed_edits() {
        for bad in [
            json!({}),
            json!({"red":[[1,1]]}),
            json!({"green":[[0,0],[1,256]]}),
            json!({"rgb":[[2,0],[2,1]]}),
            json!({"alpha":[[0,0],[255,255]]}),
        ] {
            assert!(tables(&bad).is_err());
        }
    }
}
