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

    /// Bits that a hand sets just by holding the controller. They are never a wrong press.
    pub fn touches(self) -> u32 {
        match self {
            Self::Y2015 => 0x0098_0000,
            Self::Y2026 => 0x3330_0000,
        }
    }

    /// Where the sticks, the fingers and the triggers are. What this report does not tell stays as it was.
    pub fn axes(self, report: &[u8], axes: &mut Axes) {
        if !self.is_state(report) {
            return;
        }
        let pair = |at: usize| Some([part(report, at)?, part(report, at + 2)?]);
        let set = |to: &mut [f32; 2], from: Option<[f32; 2]>| *to = from.unwrap_or(*to);
        match self {
            Self::Y2015 => {
                axes.triggers = [f32::from(report[11]) / 255.0, f32::from(report[12]) / 255.0];
                // The stick and the left pad share their place, and with both in use the reports take turns.
                let (finger, both) = (report[10] & 0x08 != 0, report[10] & 0x80 != 0);
                if finger {
                    set(&mut axes.left_pad, pair(16));
                } else {
                    set(&mut axes.left_stick, pair(16));
                }
                if !finger && !both {
                    axes.left_pad = [0.0; 2];
                }
                if finger && !both {
                    axes.left_stick = [0.0; 2];
                }
                set(&mut axes.right_pad, pair(20));
            }
            Self::Y2026 => {
                // The kind 0x47 has two more bytes before the pads.
                let pads = if report[0] == 0x47 { 20 } else { 18 };
                set(&mut axes.triggers, pair(6));
                set(&mut axes.left_stick, pair(10));
                set(&mut axes.right_stick, pair(14));
                set(&mut axes.left_pad, pair(pads));
                set(&mut axes.right_pad, pair(pads + 6));
            }
        }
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

/// A signed number of two bytes, as a share of its largest value.
fn part(bytes: &[u8], at: usize) -> Option<f32> {
    Some(f32::from(i16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?)) / 32767.0)
}

/// Each from -1 to 1, up and right are plus. The triggers are from 0 to 1: left, right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axes {
    pub left_stick: [f32; 2],
    pub right_stick: [f32; 2],
    pub left_pad: [f32; 2],
    pub right_pad: [f32; 2],
    pub triggers: [f32; 2],
}

impl Axes {
    pub fn of(&self, round: Round) -> [f32; 2] {
        match round {
            Round::LeftStick => self.left_stick,
            Round::RightStick => self.right_stick,
            Round::LeftPad => self.left_pad,
            Round::RightPad => self.right_pad,
        }
    }
}

/// What can be gone round: a stick by its edge, a pad with a finger.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Round {
    LeftStick,
    RightStick,
    LeftPad,
    RightPad,
}

impl Round {
    /// Which of the eight directions this is, if it is far enough from the middle.
    pub fn direction(self, at: [f32; 2]) -> Option<usize> {
        let far = if matches!(self, Self::LeftStick | Self::RightStick) { 0.6 } else { 0.4 };
        let [x, y] = at;
        (x.hypot(y) >= far)
            .then(|| (y.atan2(x) / std::f32::consts::FRAC_PI_4).round() as i32)
            .map(|n| n.rem_euclid(8) as usize)
    }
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

/// One control to ask for. The step is over when it was used, not by the clock.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub name: String,
    /// How to find it, in words.
    #[serde(rename = "where")]
    pub place: String,
    /// The bit this control should set, in hex.
    #[serde(default, deserialize_with = "hex_bit")]
    pub bit: Option<u32>,
    /// Press and let go so many times.
    #[serde(default)]
    pub press: Option<u32>,
    /// Hold for so many seconds.
    #[serde(default)]
    pub hold: Option<f32>,
    /// Touch nothing for so many seconds.
    #[serde(default)]
    pub still: Option<f32>,
    /// Go round all of these.
    #[serde(default)]
    pub round: Vec<Round>,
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
                assert!(step.bit.is_none_or(|bit| bit.count_ones() == 1), "{}", step.id);
                assert!(!step.name.is_empty() && step.place.ends_with('.'), "{}", step.id);
                let ways = [step.press.is_some(), step.hold.is_some(), step.still.is_some(), !step.round.is_empty()];
                assert_eq!(ways.iter().filter(|&&way| way).count(), 1, "{} has one way to end", step.id);
                assert!(step.bit.is_some() || !(ways[0] || ways[1]), "{} needs its bit", step.id);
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
    fn the_stick_and_the_left_pad_of_2015_share_their_place() {
        let mut report = vec![0; 64];
        report[..4].copy_from_slice(&[1, 0, 1, 0x3c]);
        report[16..18].copy_from_slice(&32767_i16.to_le_bytes());
        let mut axes = Axes::default();
        Model::Y2015.axes(&report, &mut axes);
        assert_eq!((axes.left_stick, axes.left_pad), ([1.0, 0.0], [0.0, 0.0]));
        // Both are in use, and this report is about the pad: the stick stays where it was.
        report[10] = 0x88;
        report[16..18].copy_from_slice(&(-32767_i16).to_le_bytes());
        Model::Y2015.axes(&report, &mut axes);
        assert_eq!((axes.left_stick, axes.left_pad), ([1.0, 0.0], [-1.0, 0.0]));
        report[10] = 0x08;
        Model::Y2015.axes(&report, &mut axes);
        assert_eq!(axes.left_stick, [0.0, 0.0]);
    }

    #[test]
    fn eight_directions() {
        assert_eq!(Round::LeftStick.direction([1.0, 0.0]), Some(0));
        assert_eq!(Round::LeftStick.direction([0.0, 1.0]), Some(2));
        assert_eq!(Round::LeftStick.direction([-1.0, -0.01]), Some(4));
        assert_eq!(Round::LeftStick.direction([0.7, -0.7]), Some(7));
        assert_eq!(Round::LeftStick.direction([0.3, 0.3]), None);
        assert_eq!(Round::LeftPad.direction([0.3, 0.3]), Some(1));
    }

    #[test]
    fn a_report_of_an_unknown_kind_is_not_state() {
        assert!(!Model::Y2026.is_state(&[0x43; 46]));
        assert!(!Model::Y2015.is_state(&[1, 0, 5, 0x3c].repeat(16)));
        assert!(!Model::Y2026.is_state(&[]));
    }
}
