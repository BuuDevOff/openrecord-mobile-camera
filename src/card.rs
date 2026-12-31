//! The card shown while there is no camera: the code to scan and what to do.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use qrcodegen::{QrCode, QrCodeEcc};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::Database;
use resvg::usvg::{Options, Tree};

use crate::decode::Frame;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

/// What the card says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    /// Scan this.
    Code {
        /// The address of the page.
        url: String,
        /// What follows it in the code.
        secret: String,
        /// The phone was here and left.
        left: bool,
    },
    /// The phone is here, its camera is not on.
    Joined,
    /// This computer has no local address, or the one chosen is gone.
    NoNetwork,
    /// The port could not be opened.
    NoPort,
}

/// The fonts of the system: one file where it is known, all of them
/// elsewhere.
fn fonts() -> Arc<Database> {
    static FONTS: OnceLock<Arc<Database>> = OnceLock::new();
    Arc::clone(FONTS.get_or_init(|| {
        let mut fonts = Database::new();
        for name in ["segoeui.ttf", "seguisb.ttf"] {
            let folder = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
            let _ = fonts.load_font_file(format!("{folder}/Fonts/{name}"));
        }
        if fonts.is_empty() {
            fonts.load_system_fonts();
        }
        let family = fonts
            .faces()
            .find(|face| {
                let names = ["Segoe UI", "Helvetica Neue", "DejaVu Sans", "Noto Sans"];
                face.families
                    .iter()
                    .any(|(name, _)| names.contains(&name.as_str()))
            })
            .or_else(|| fonts.faces().next())
            .and_then(|face| face.families.first().map(|(name, _)| name.clone()));
        if let Some(family) = family {
            fonts.set_sans_serif_family(family);
        }
        Arc::new(fonts)
    }))
}

/// The squares of the code of `text`, `size` wide, as the path of an SVG.
fn code(text: &str, size: f32) -> Option<String> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let one = size / code.size() as f32;
    let mut path = String::new();
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                let _ = write!(path, "M{x} {y}h1v1h-1z");
            }
        }
    }
    Some(format!(
        "<path transform=\"scale({one})\" shape-rendering=\"crispEdges\" fill=\"#14101f\" d=\"{path}\"/>"
    ))
}

fn text(out: &mut String, (x, y): (u32, u32), size: u32, color: &str, bold: bool, text: &str) {
    let weight = if bold { 600 } else { 400 };
    let _ = write!(
        out,
        "<text x=\"{x}\" y=\"{y}\" font-family=\"sans-serif\" font-size=\"{size}\" \
         font-weight=\"{weight}\" fill=\"{color}\">{text}</text>"
    );
}

const WHITE: &str = "#ffffff";
const PALE: &str = "#b9aede";

/// A phone, drawn where the code is when there is none.
const PHONE: &str = r##"<g transform="translate(230 170)" fill="none" stroke="#a78bfa" stroke-width="14" stroke-linejoin="round">
<rect width="200" height="380" rx="34"/><circle cx="100" cy="150" r="46"/><circle cx="100" cy="150" r="14" fill="#a78bfa"/><path d="M76 338h48" stroke-linecap="round"/></g>"##;

fn svg(card: &Card) -> String {
    let mut body = String::new();
    let title = |body: &mut String, english: &str, french: &str| {
        text(body, (650, 262), 44, WHITE, true, english);
        text(body, (650, 312), 30, PALE, false, french);
    };
    match card {
        Card::Code { url, secret, left } => {
            let whole = format!("{url}/#{secret}");
            body.push_str(
                "<rect x=\"100\" y=\"120\" width=\"480\" height=\"480\" rx=\"36\" fill=\"#fff\"/>",
            );
            if let Some(code) = code(&whole, 400.0) {
                let _ = write!(body, "<g transform=\"translate(140 160)\">{code}</g>");
            }
            if *left {
                title(&mut body, "The phone left", "Le téléphone est parti");
            } else {
                title(
                    &mut body,
                    "Scan with your phone",
                    "Scannez avec votre téléphone",
                );
            }
            let cable = url.contains("localhost");
            let lines = if cable {
                [
                    "By USB cable, after: adb reverse",
                    "Par câble USB, après : adb reverse",
                ]
            } else {
                [
                    "On the same Wi-Fi as this computer",
                    "Sur le même Wi-Fi que cet ordinateur",
                ]
            };
            text(&mut body, (650, 398), 26, WHITE, false, lines[0]);
            text(&mut body, (650, 432), 22, PALE, false, lines[1]);
            let line = "The browser warns you once: continue";
            text(&mut body, (650, 492), 26, WHITE, false, line);
            let line = "Le navigateur avertit une fois : continuez";
            text(&mut body, (650, 526), 22, PALE, false, line);
            text(&mut body, (650, 588), 22, "#8f82b8", false, url);
        }
        Card::Joined => {
            body.push_str(PHONE);
            title(&mut body, "Phone connected", "Téléphone connecté");
            let line = "Turn its camera on, on its screen";
            text(&mut body, (650, 398), 26, WHITE, false, line);
            let line = "Activez sa caméra, sur son écran";
            text(&mut body, (650, 432), 22, PALE, false, line);
        }
        Card::NoNetwork => {
            body.push_str(PHONE);
            title(&mut body, "No local network", "Pas de réseau local");
            let line = "Connect this computer to your Wi-Fi or router";
            text(&mut body, (650, 398), 26, WHITE, false, line);
            let line = "Reliez cet ordinateur à votre Wi-Fi ou à votre box";
            text(&mut body, (650, 432), 22, PALE, false, line);
        }
        Card::NoPort => {
            body.push_str(PHONE);
            title(
                &mut body,
                "The phone cannot connect",
                "Connexion impossible",
            );
            let line = "The system refused to open a port";
            text(&mut body, (650, 398), 26, WHITE, false, line);
            let line = "Le système a refusé d'ouvrir un port";
            text(&mut body, (650, 432), 22, PALE, false, line);
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{HEIGHT}\">\
         <defs><linearGradient id=\"b\" x2=\"1\" y2=\"1\"><stop stop-color=\"#1d1433\"/>\
         <stop offset=\"1\" stop-color=\"#0d0a14\"/></linearGradient></defs>\
         <rect width=\"{WIDTH}\" height=\"{HEIGHT}\" rx=\"48\" fill=\"url(#b)\"/>{body}</svg>"
    )
}

/// Draw `card`.
#[must_use]
pub fn draw(card: &Card) -> Option<Frame> {
    let options = Options {
        fontdb: fonts(),
        ..Options::default()
    };
    let tree = Tree::from_str(&svg(card), &options).ok()?;
    let mut pixels = Pixmap::new(WIDTH, HEIGHT)?;
    resvg::render(&tree, Transform::identity(), &mut pixels.as_mut());
    let straight = pixels.pixels().iter().flat_map(|pixel| {
        let pixel = pixel.demultiply();
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
    });
    Some(Frame {
        width: WIDTH,
        height: HEIGHT,
        rgba: straight.collect(),
    })
}

/// A picture that lets everything through.
#[must_use]
pub fn nothing() -> Frame {
    Frame {
        width: 16,
        height: 9,
        rgba: vec![0; 16 * 9 * 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_in_the_card_square_for_square() {
        let url = "https://192.168.100.200:47811";
        let secret = "0123456789abcdef0123456789abcdef";
        let card = draw(&Card::Code {
            url: url.into(),
            secret: secret.into(),
            left: false,
        })
        .unwrap();
        let code = QrCode::encode_text(&format!("{url}/#{secret}"), QrCodeEcc::Medium).unwrap();
        let one = 400.0 / code.size() as f32;
        for y in 0..code.size() {
            for x in 0..code.size() {
                let middle = |n: i32, from: f32| ((n as f32 + 0.5) * one + from) as usize;
                let at = (middle(y, 160.0) * WIDTH as usize + middle(x, 140.0)) * 4;
                let dark = card.rgba[at] < 128;
                assert_eq!(dark, code.get_module(x, y), "{x} {y}");
            }
        }
        assert_eq!(card.rgba[3], 0, "round corners let the scene through");
    }

    #[test]
    fn every_card_has_text_and_is_another_picture() {
        if fonts().is_empty() {
            // A system without fonts shows the drawings alone.
            return;
        }
        let cards = [Card::Joined, Card::NoNetwork, Card::NoPort];
        let drawn = cards.map(|card| draw(&card).unwrap().rgba);
        assert!(drawn[0] != drawn[1] && drawn[1] != drawn[2]);
    }
}
