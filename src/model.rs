//! What is known about the two controllers: their USB numbers, the steps to ask for, and where a
//! report keeps its buttons, its counter and its clock.

use serde::Deserialize;

pub const VALVE: u16 = 0x28de;
/// The gamepad Steam makes for games out of the real controller.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const STEAM_TWIN: u16 = 0x11ff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Y2015,
    Y2026,
}

impl Model {
    pub fn of(product: u16) -> Option<Self> {
        match product {
            0x1102 | 0x1106 | 0x1142 => Some(Self::Y2015),
            0x1302..=0x1305 => Some(Self::Y2026),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Y2015 => "2015",
            Self::Y2026 => "2026",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Y2015, Self::Y2026].into_iter().find(|model| model.name() == name)
    }

    pub fn steps(self) -> Vec<Step> {
        let text = match self {
            Self::Y2015 => include_str!("../steps/2015.json"),
            Self::Y2026 => include_str!("../steps/2026.json"),
        };
        serde_json::from_str(text).expect("the steps are checked by a test")
    }

    /// Is this a report about buttons and axes? Only these are written whole. Of any other report the
    /// file keeps the number and the length: what is inside is not known, and it could be a serial number.
    pub fn is_state(self, report: &[u8]) -> bool {
        match self {
            Self::Y2015 => report.len() >= 24 && report[..3] == [1, 0, 1],
            Self::Y2026 => report.len() >= 30 && matches!(report[0], 0x42 | 0x45 | 0x47),
        }
    }

    pub fn buttons(self, report: &[u8]) -> Option<u32> {
        if !self.is_state(report) {
            return None;
        }
        Some(match self {
            Self::Y2015 => u32::from_le_bytes([report[8], report[9], report[10], 0]),
            Self::Y2026 => le32(report, 2)?,
        })
    }

    /// The number the controller gives to each report, and how many values it has before it starts again.
    pub fn counter(self, report: &[u8]) -> Option<(u32, u64)> {
        if !self.is_state(report) {
            return None;
        }
        match self {
            Self::Y2015 => Some((le32(report, 4)?, 1 << 32)),
            Self::Y2026 => Some((u32::from(report[1]), 1 << 8)),
        }
    }

    /// The controller's own clock, in microseconds. It belongs to the motion sensor.
    pub fn clock(self, report: &[u8]) -> Option<u32> {
        match (self, report.first()?) {
            (Self::Y2026, 0x42 | 0x45) => le32(report, 30),
            (Self::Y2026, 0x47) => le32(report, 32),
            _ => None,
        }
    }
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// How the controller is connected, as far as its number tells.
pub fn path_of(product: u16) -> &'static str {
    match product {
        0x1102 | 0x1302 => "cable",
        0x1106 | 0x1303 => "bluetooth",
        0x1142 | 0x1304 | 0x1305 => "receiver",
        _ => "unknown",
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub say: String,
    pub secs: f32,
    /// The bit this control should set, in hex.
    #[serde(default, deserialize_with = "hex_bit")]
    pub bit: Option<u32>,
    /// How many presses were asked for.
    #[serde(default)]
    pub presses: Option<u32>,
}

fn hex_bit<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<u32>, D::Error> {
    let text = String::deserialize(from)?;
    u32::from_str_radix(&text, 16).map(Some).map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn steps_are_readable_and_each_asks_for_one_bit() {
        for model in [Model::Y2015, Model::Y2026] {
            let steps = model.steps();
            let ids: HashSet<_> = steps.iter().map(|step| step.id.as_str()).collect();
            assert_eq!(ids.len(), steps.len(), "{} has two steps of one name", model.name());
            assert_eq!(steps[0].id, "rest");
            for step in &steps {
                assert!(step.secs >= 3.0, "{} is too short", step.id);
                assert!(step.bit.is_none_or(|bit| bit.count_ones() == 1), "{}", step.id);
            }
        }
    }

    #[test]
    fn buttons_are_read_from_their_place() {
        let mut new = vec![0; 46];
        new[0] = 0x45;
        new[2..6].copy_from_slice(&0x2000_0001_u32.to_le_bytes());
        assert_eq!(Model::Y2026.buttons(&new), Some(0x2000_0001));

        let mut old = vec![0; 64];
        old[..4].copy_from_slice(&[1, 0, 1, 0x3c]);
        old[8..11].copy_from_slice(&[0x80, 0, 0x40]);
        assert_eq!(Model::Y2015.buttons(&old), Some(0x0040_0080));
    }

    #[test]
    fn a_report_of_an_unknown_kind_is_not_state() {
        assert!(!Model::Y2026.is_state(&[0x43; 46]));
        assert!(!Model::Y2015.is_state(&[1, 0, 5, 0x3c].repeat(16)));
        assert!(!Model::Y2026.is_state(&[]));
    }
}
