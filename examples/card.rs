//! Writes the card of the listing, with a made-up address and code:
//! `cargo run --example card -- card.png`. It is drawn as the plugin does.

use std::io::BufWriter;

use mobile_camera::card::{draw, Card};

fn main() {
    let path = std::env::args().nth(1).expect("a path");
    let card = Card::Code {
        url: "https://192.168.1.20:47811".into(),
        secret: "0123456789abcdef0123456789abcdef".into(),
        left: false,
    };
    let frame = draw(&card).expect("a card");
    let file = std::fs::File::create(path).expect("a file");
    let mut out = png::Encoder::new(BufWriter::new(file), frame.width, frame.height);
    out.set_color(png::ColorType::Rgba);
    out.write_header()
        .and_then(|mut out| out.write_image_data(&frame.rgba))
        .expect("a picture");
}
