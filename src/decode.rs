//! Turns what the phone sends into pictures.

#[cfg(windows)]
mod h264;
mod yuv;

use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::wire::Colors;

/// Longest side of a picture taken.
const MAX_LONG: usize = 1920;
/// Its shortest side at most, with the edge a codec may add.
const MAX_SHORT: usize = 1088;

/// After this many H.264 units without a picture, a key one is asked for.
#[cfg(windows)]
const SILENT: u32 = 6;

/// Whether this system decodes H.264 with what it has.
pub const H264: bool = cfg!(windows);

/// A picture: red, green, blue and alpha.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The bytes are not a picture, or one too large.
    Broken,
    /// An H.264 picture that needs one that is not there.
    NeedsKey,
    /// This system has no decoder.
    NoDecoder,
}

fn fits(width: usize, height: usize) -> bool {
    width.min(height) >= 2 && width.max(height) <= MAX_LONG && width.min(height) <= MAX_SHORT
}

#[derive(Default)]
pub struct Decoder {
    /// The memory of a picture not shown any more, to draw the next in.
    spare: Vec<u8>,
    #[cfg(windows)]
    h264: Option<h264::H264>,
    /// How many H.264 units in a row gave no picture.
    #[cfg(windows)]
    silent: u32,
}

impl Decoder {
    /// Give back the memory of a picture.
    pub fn give_back(&mut self, rgba: Vec<u8>) {
        if rgba.capacity() > self.spare.capacity() {
            self.spare = rgba;
        }
    }

    /// Forget the stream: the next H.264 picture has to be a key one.
    pub fn restart(&mut self) {
        #[cfg(windows)]
        {
            self.h264 = None;
        }
    }

    /// Give back all memory.
    pub fn rest(&mut self) {
        self.restart();
        self.spare = Vec::new();
    }

    pub fn jpeg(&mut self, data: &[u8]) -> Result<Frame, Problem> {
        let options = DecoderOptions::default()
            .jpeg_set_out_colorspace(ColorSpace::RGBA)
            .set_max_width(MAX_LONG)
            .set_max_height(MAX_LONG);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
        decoder.decode_headers().map_err(|_| Problem::Broken)?;
        let (width, height) = decoder.dimensions().ok_or(Problem::Broken)?;
        if !fits(width, height) || decoder.output_buffer_size() != Some(width * height * 4) {
            return Err(Problem::Broken);
        }
        let mut rgba = std::mem::take(&mut self.spare);
        rgba.resize(width * height * 4, 255);
        let decoded = decoder.decode_into(&mut rgba);
        if decoded.is_err() {
            self.spare = rgba;
            return Err(Problem::Broken);
        }
        Ok(Frame {
            width: width as u32,
            height: height as u32,
            rgba,
        })
    }

    /// Decode one access unit taken at `at`; the newest picture it gives,
    /// and when that one was taken.
    #[cfg(windows)]
    pub fn h264(
        &mut self,
        (at, key, colors): (f64, bool, Colors),
        data: &[u8],
    ) -> Result<Option<(f64, Frame)>, Problem> {
        if self.h264.is_none() {
            if !key {
                return Err(Problem::NeedsKey);
            }
            self.h264 = Some(h264::H264::open().map_err(|_| Problem::NoDecoder)?);
            self.silent = 0;
        }
        let Some(decoder) = &mut self.h264 else {
            return Err(Problem::NoDecoder);
        };
        let decoded = decoder.decode(at, data, colors, &mut self.spare);
        // The decoder passes over what it cannot read and says nothing.
        self.silent = match &decoded {
            Ok(Some(_)) => 0,
            _ => self.silent + 1,
        };
        if decoded.is_err() || self.silent >= SILENT {
            self.h264 = None;
            return Err(Problem::NeedsKey);
        }
        decoded.map_err(|_| Problem::NeedsKey)
    }

    #[cfg(not(windows))]
    pub fn h264(
        &mut self,
        _: (f64, bool, Colors),
        _: &[u8],
    ) -> Result<Option<(f64, Frame)>, Problem> {
        Err(Problem::NoDecoder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 32 x 16, red on the left and blue on the right, made with a canvas.
    const JPEG: &[u8] = include_bytes!("../tests/data/red-blue.jpg");

    #[test]
    fn a_jpeg_picture_is_decoded_opaque_and_its_memory_used_again() {
        let mut decoder = Decoder::default();
        let frame = decoder.jpeg(JPEG).unwrap();
        assert_eq!((frame.width, frame.height), (32, 16));
        let left = &frame.rgba[..4];
        let right = &frame.rgba[31 * 4..32 * 4];
        assert!(left[0] > 230 && left[2] < 30 && left[3] == 255, "{left:?}");
        assert!(right[2] > 230 && right[0] < 30 && right[3] == 255);
        let memory = frame.rgba.as_ptr();
        decoder.give_back(frame.rgba);
        assert_eq!(decoder.jpeg(JPEG).unwrap().rgba.as_ptr(), memory);
    }

    #[test]
    fn what_is_not_a_picture_is_refused() {
        let mut decoder = Decoder::default();
        for cut in [0, 1, 20, 200] {
            assert!(decoder.jpeg(&JPEG[..cut.min(JPEG.len() / 2)]).is_err());
        }
        assert!(decoder.jpeg(&[0xff; 4096]).is_err());
        assert!(fits(1920, 1080) && fits(1080, 1920) && !fits(1920, 1920) && !fits(0, 9));
    }

    #[test]
    fn h264_starts_with_a_key_picture() {
        let given = (0.0, false, Colors::default());
        let refused = if H264 {
            Problem::NeedsKey
        } else {
            Problem::NoDecoder
        };
        assert_eq!(Decoder::default().h264(given, &[0; 40]), Err(refused));
    }
}
