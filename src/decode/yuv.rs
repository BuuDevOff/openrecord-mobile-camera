//! NV12, what a video decoder writes, to red, green and blue.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::wire::Colors;

/// A picture in NV12: a plane of light, then one of colour, half its size.
pub struct Nv12<'a> {
    pub light: &'a [u8],
    pub color: &'a [u8],
    /// Bytes from a row to the next, in both.
    pub stride: usize,
}

/// How much each value counts. A product of 16-bit numbers of which only the
/// upper half is kept is what processors do fastest: light is given in 128ths
/// and its weight in 16384ths, a colour in 256ths and its weight in 8192ths,
/// and both products come out in 32nds.
struct Weights {
    light: i16,
    black: i16,
    red: i16,
    green_u: i16,
    green_v: i16,
    blue: i16,
}

impl Weights {
    fn of(colors: Colors) -> Self {
        let (kr, kb) = if colors.bt601 {
            (0.299, 0.114)
        } else {
            (0.2126, 0.0722)
        };
        let kg = 1.0 - kr - kb;
        let (light, chroma, black) = if colors.full_range {
            (1.0, 1.0, 0)
        } else {
            (255.0 / 219.0, 255.0 / 224.0, 16)
        };
        let color = |weight: f64| (weight * chroma * 8_192.0).round() as i16;
        Self {
            light: (light * 16_384_f64).round() as i16,
            black,
            red: color(2.0 * (1.0 - kr)),
            green_u: color(-2.0 * (1.0 - kb) * kb / kg),
            green_v: color(-2.0 * (1.0 - kr) * kr / kg),
            blue: color(2.0 * (1.0 - kb)),
        }
    }
}

fn high(one: i16, other: i16) -> i16 {
    ((i32::from(one) * i32::from(other)) >> 16) as i16
}

/// Write `picture`, `width` by `height` and both even, into `rgba`. `None`
/// when a plane is too short.
pub fn to_rgba(
    picture: &Nv12<'_>,
    (width, height): (usize, usize),
    colors: Colors,
    rgba: &mut Vec<u8>,
) -> Option<()> {
    let Nv12 {
        light,
        color,
        stride,
    } = *picture;
    let whole = |rows: usize| (rows * stride + width).saturating_sub(stride);
    if width == 0
        || stride < width
        || light.len() < whole(height)
        || color.len() < whole(height / 2)
    {
        return None;
    }
    let weights = Weights::of(colors);
    rgba.resize(width * height * 4, 255);
    // What the colour adds to each pixel of two rows: to red, green and blue.
    let mut added = [vec![0; width], vec![0; width], vec![0; width]];
    for (pair, out) in rgba.chunks_exact_mut(width * 8).enumerate() {
        tint(&color[pair * stride..][..width], &weights, &mut added);
        for (row, out) in out.chunks_exact_mut(width * 4).enumerate() {
            let light = &light[(pair * 2 + row) * stride..][..width];
            line(light, &added, &weights, out);
        }
    }
    Some(())
}

fn tint(color: &[u8], weights: &Weights, [red, green, blue]: &mut [Vec<i16>; 3]) {
    fn two(plane: &mut [i16], color: &[u8], of: impl Fn(i16, i16) -> i16) {
        let pairs = plane.as_chunks_mut::<2>().0.iter_mut();
        for (two, uv) in pairs.zip(color.as_chunks::<2>().0) {
            let [u, v] = uv.map(|value| (i16::from(value) - 128) * 256);
            *two = [of(u, v); 2];
        }
    }
    two(red, color, |_, v| high(v, weights.red));
    two(green, color, |u, v| {
        high(u, weights.green_u) + high(v, weights.green_v)
    });
    two(blue, color, |u, _| high(u, weights.blue));
}

fn line(light: &[u8], [red, green, blue]: &[Vec<i16>; 3], weights: &Weights, out: &mut [u8]) {
    let added = red.iter().zip(green).zip(blue);
    let pixels = out.as_chunks_mut::<4>().0.iter_mut();
    for ((out, light), ((red, green), blue)) in pixels.zip(light).zip(added) {
        // Half of a 32nd more, to round.
        let y = high((i16::from(*light) - weights.black) * 128, weights.light) + 16;
        let byte = |add: &i16| ((y + add) >> 5).clamp(0, 255) as u8;
        *out = [byte(red), byte(green), byte(blue), 255];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(y: u8, u: u8, v: u8, colors: Colors) -> [u8; 3] {
        // A row of 2 pixels in 3 bytes: the stride is not the width.
        let light = [y, y, 0, y, y];
        let mut rgba = Vec::new();
        let picture = Nv12 {
            light: &light,
            color: &[u, v],
            stride: 3,
        };
        to_rgba(&picture, (2, 2), colors, &mut rgba).unwrap();
        assert!(rgba.as_chunks::<4>().0.iter().all(|p| p == &rgba[..4]));
        [rgba[0], rgba[1], rgba[2]]
    }

    #[test]
    fn colours_come_back_in_each_way_they_are_written() {
        let near = |got: [u8; 3], wanted: [u8; 3]| {
            let close = got.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(close, "{got:?} is not {wanted:?}");
        };
        let of = |full_range, bt601| Colors { full_range, bt601 };
        near(one(16, 128, 128, of(false, false)), [0, 0, 0]);
        near(one(235, 128, 128, of(false, true)), [255, 255, 255]);
        near(one(255, 128, 128, of(true, false)), [255, 255, 255]);
        // Pure red, as each standard writes it.
        near(one(63, 102, 240, of(false, false)), [255, 0, 0]);
        near(one(81, 90, 240, of(false, true)), [255, 0, 0]);
        near(one(76, 85, 255, of(true, true)), [254, 0, 0]);
    }

    /// Not a check: `cargo test --release speed -- --ignored --nocapture`.
    #[test]
    #[ignore = "its numbers belong to the machine it runs on"]
    fn speed() {
        let (width, height) = (1920, 1080);
        let picture = Nv12 {
            light: &vec![90; width * height],
            color: &vec![140; width * height / 2],
            stride: width,
        };
        let mut rgba = Vec::new();
        let mut times: Vec<f64> = (0..50)
            .map(|_| {
                let start = std::time::Instant::now();
                to_rgba(&picture, (width, height), Colors::default(), &mut rgba).unwrap();
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("1920 x 1080: {:.2} ms", times[25]);
    }

    #[test]
    fn a_plane_too_short_is_refused() {
        let picture = Nv12 {
            light: &[0; 10],
            color: &[0; 8],
            stride: 4,
        };
        let mut rgba = Vec::new();
        assert!(to_rgba(&picture, (4, 4), Colors::default(), &mut rgba).is_none());
    }
}
