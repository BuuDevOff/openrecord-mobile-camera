//! What the user can set on the source.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use openrecord_plugin_kit::protocol::settings::{Choice, Label, Setting};
use serde::Serialize;

use crate::network::Place;

/// What the phone is asked for. It is told each time it sends something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Wanted {
    /// `back` or `front`.
    pub camera: &'static str,
    /// The long side, in pixels.
    pub long: u32,
    /// The short side.
    pub short: u32,
    pub fps: u32,
    /// Quarter turns are made on the phone: 0, 90, 180 or 270.
    pub turn: u32,
    pub mirror: bool,
    /// 0 light, 1 normal, 2 high.
    pub quality: u8,
    /// H.264, when both sides can. Otherwise JPEG pictures.
    pub h264: bool,
    pub sound: bool,
}

/// What the source shows once the phone left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Away {
    Code,
    Last,
    Nothing,
}

/// The settings of one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub wanted: Wanted,
    pub away: Away,
    /// The address of this computer to use, or the one found.
    pub address: Option<Ipv4Addr>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::read(&BTreeMap::new())
    }
}

impl Settings {
    /// Read what OpenRecord hands over: a value for each setting offered.
    pub fn read(values: &BTreeMap<String, String>) -> Self {
        let value = |key: &str| values.get(key).map_or("", String::as_str);
        let (long, short) = match value("size") {
            "360" => (640, 360),
            "1080" => (1920, 1080),
            _ => (1280, 720),
        };
        Self {
            wanted: Wanted {
                camera: if value("camera") == "front" {
                    "front"
                } else {
                    "back"
                },
                long,
                short,
                fps: match value("fps") {
                    "15" => 15,
                    "24" => 24,
                    "60" => 60,
                    _ => 30,
                },
                turn: match value("turn") {
                    "90" => 90,
                    "180" => 180,
                    "270" => 270,
                    _ => 0,
                },
                mirror: value("mirror") == "true",
                quality: match value("quality") {
                    "light" => 0,
                    "high" => 2,
                    _ => 1,
                },
                h264: value("format") != "jpeg",
                sound: value("sound") == "true",
            },
            away: match value("away") {
                "last" => Away::Last,
                "nothing" => Away::Nothing,
                _ => Away::Code,
            },
            address: value("address").parse().ok(),
        }
    }
}

/// A text in English and in French.
fn label(english: &str, french: &str) -> Label {
    Label::from([
        ("en".to_owned(), english.to_owned()),
        ("fr".to_owned(), french.to_owned()),
    ])
}

fn choice(key: &str, name: Label, default: &str, options: &[(&str, &str, &str)]) -> Setting {
    let options = options.iter().map(|(value, english, french)| Choice {
        value: (*value).to_owned(),
        label: label(english, french),
    });
    Setting::Choice {
        key: key.to_owned(),
        label: name,
        options: options.collect(),
        default: default.to_owned(),
    }
}

fn toggle(key: &str, label: Label) -> Setting {
    Setting::Toggle {
        key: key.to_owned(),
        label,
        default: false,
    }
}

/// What the plugin offers, with the addresses this computer has now.
pub fn offered(places: &[Place]) -> Vec<Setting> {
    let mut addresses = vec![Choice {
        value: "auto".to_owned(),
        label: label("Automatic", "Automatique"),
    }];
    addresses.extend(places.iter().take(24).map(|place| {
        // A label holds 64 characters and no control character.
        let name: String = place.name.chars().filter(|c| !c.is_control()).collect();
        let name: String = name.trim().chars().take(40).collect();
        let text = format!("{} ({name})", place.address);
        Choice {
            value: place.address.to_string(),
            label: label(&text, &text),
        }
    }));
    addresses.push(Choice {
        value: Ipv4Addr::LOCALHOST.to_string(),
        label: label("USB cable, Android (adb)", "Câble USB, Android (adb)"),
    });
    vec![
        choice(
            "camera",
            label("Camera", "Caméra"),
            "back",
            &[("back", "Back", "Arrière"), ("front", "Front", "Avant")],
        ),
        choice(
            "size",
            label("Resolution", "Résolution"),
            "720",
            &[
                ("360", "640 x 360", "640 x 360"),
                ("720", "1280 x 720", "1280 x 720"),
                ("1080", "1920 x 1080", "1920 x 1080"),
            ],
        ),
        choice(
            "fps",
            label("Frames per second", "Images par seconde"),
            "30",
            &[
                ("15", "15", "15"),
                ("24", "24", "24"),
                ("30", "30", "30"),
                ("60", "60", "60"),
            ],
        ),
        choice(
            "turn",
            label("Rotation", "Rotation"),
            "0",
            &[
                ("0", "None", "Aucune"),
                ("90", "90° clockwise", "90° vers la droite"),
                ("180", "180°", "180°"),
                ("270", "90° counterclockwise", "90° vers la gauche"),
            ],
        ),
        toggle("mirror", label("Mirror", "Miroir")),
        choice(
            "quality",
            label("Quality", "Qualité"),
            "normal",
            &[
                ("light", "Light", "Légère"),
                ("normal", "Normal", "Normale"),
                ("high", "High", "Haute"),
            ],
        ),
        choice(
            "format",
            label("Video sent as", "Vidéo envoyée en"),
            "auto",
            &[
                ("auto", "H.264 when possible", "H.264 si possible"),
                ("jpeg", "JPEG pictures", "Images JPEG"),
            ],
        ),
        toggle("sound", label("Sound of the phone", "Son du téléphone")),
        choice(
            "away",
            label("When the phone leaves", "Quand le téléphone part"),
            "code",
            &[
                ("code", "Show the code", "Afficher le code"),
                ("last", "Keep the last picture", "Garder la dernière image"),
                ("nothing", "Show nothing", "Ne rien afficher"),
            ],
        ),
        Setting::Choice {
            key: "address".to_owned(),
            label: label("Address of this computer", "Adresse de cet ordinateur"),
            options: addresses,
            default: "auto".to_owned(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use openrecord_plugin_kit::protocol::settings::may_be_offered;

    use super::*;

    #[test]
    fn openrecord_takes_what_is_offered_and_its_first_values_are_the_default() {
        let places = [Place {
            address: Ipv4Addr::new(192, 168, 1, 20),
            name: "Wi-Fi \u{7} with a name far longer than what a label can hold here".into(),
        }];
        let offered = offered(&places);
        assert!(may_be_offered(&offered));
        let first = offered.iter().map(|one| match one {
            Setting::Choice { key, default, .. } => (key.clone(), default.clone()),
            Setting::Toggle { key, default, .. } => (key.clone(), default.to_string()),
            other => panic!("{other:?} is not offered"),
        });
        assert_eq!(Settings::read(&first.collect()), Settings::default());
    }

    #[test]
    fn values_are_read() {
        let values = [
            ("camera", "front"),
            ("size", "1080"),
            ("fps", "60"),
            ("turn", "270"),
            ("format", "jpeg"),
            ("sound", "true"),
            ("away", "last"),
            ("address", "10.0.0.7"),
        ];
        let values = values.map(|(key, value)| (key.to_owned(), value.to_owned()));
        let read = Settings::read(&values.into());
        assert_eq!(read.wanted.camera, "front");
        assert_eq!((read.wanted.long, read.wanted.short), (1920, 1080));
        assert_eq!((read.wanted.fps, read.wanted.turn), (60, 270));
        assert!(!read.wanted.h264 && read.wanted.sound);
        assert_eq!(read.away, Away::Last);
        assert_eq!(read.address, Some(Ipv4Addr::new(10, 0, 0, 7)));
    }
}
