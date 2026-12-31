//! The H.264 decoder of Windows (Media Foundation), in software: nothing is
//! asked of the graphics card. The only module that calls the system
//! directly.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::VecDeque;
use std::mem::ManuallyDrop;

use windows::core::{w, Error, Result};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264DecoderMFT, IMFSample, IMFTransform, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_H264,
    MFVideoFormat_NV12, MFSTARTUP_LITE, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE,
    MF_MT_SUBTYPE, MF_VERSION,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoDecrementMTAUsage, CoIncrementMTAUsage, CLSCTX_INPROC_SERVER,
    CO_MTA_USAGE_COOKIE,
};
use windows::Win32::System::LibraryLoader::LoadLibraryW;

use super::yuv::{to_rgba, Nv12};
use super::{fits, Frame};
use crate::wire::Colors;

/// A share of Media Foundation, and of the apartment its objects live in:
/// while one is held, every thread that joined no other apartment is in it.
struct Runtime(CO_MTA_USAGE_COOKIE);

impl Runtime {
    fn start() -> Result<Self> {
        // Some editions of Windows come without Media Foundation. The
        // program is linked so that these are loaded at the first call only.
        for library in [w!("mfplat.dll"), w!("msmpeg2vdec.dll")] {
            // SAFETY: a constant name; the library is never unloaded.
            unsafe { LoadLibraryW(library) }?;
        }
        // SAFETY: no argument; given back in `drop`.
        let cookie = unsafe { CoIncrementMTAUsage() }?;
        // SAFETY: constants; `MFShutdown` is called once for it, in `drop`.
        if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
            // SAFETY: the cookie just given, given back once.
            let _ = unsafe { CoDecrementMTAUsage(cookie) };
            return Err(error);
        }
        Ok(Self(cookie))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: once for the `MFStartup` of `start`.
        let _ = unsafe { MFShutdown() };
        // SAFETY: the cookie of `start`, given back once.
        let _ = unsafe { CoDecrementMTAUsage(self.0) };
    }
}

/// How the decoder writes its pictures.
#[derive(Debug, Clone, Copy, Default)]
struct Layout {
    stride: usize,
    rows: usize,
    width: usize,
    height: usize,
}

pub struct H264 {
    transform: IMFTransform,
    layout: Layout,
    /// The bytes of what the decoder writes in, unless it brings its own. A
    /// new one each time: it does not write in the same twice.
    room: Option<u32>,
    /// When the pictures inside the decoder were taken. The phone sends no
    /// picture that needs a later one, so they come out in order.
    inside: VecDeque<f64>,
    // Last: given back after the transform.
    _runtime: Runtime,
}

// SAFETY: the objects are made in the multithreaded apartment, where any
// thread may use them, and `&mut self` keeps to one thread at a time. No
// thread of this program joins another apartment.
unsafe impl Send for H264 {}

impl H264 {
    pub fn open() -> Result<Self> {
        let runtime = Runtime::start()?;
        // SAFETY: a constant class; the thread is in the multithreaded
        // apartment `runtime` keeps.
        let transform: IMFTransform =
            unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER) }?;
        // SAFETY: calls on objects owned here, with constants.
        unsafe {
            // A picture comes out as soon as it is decoded.
            transform.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            // Only to begin with: the stream says its own.
            input.SetUINT64(&MF_MT_FRAME_SIZE, (1280 << 32) | 720)?;
            transform.SetInputType(0, &input, 0)?;
        }
        let mut decoder = Self {
            transform,
            layout: Layout::default(),
            room: None,
            inside: VecDeque::new(),
            _runtime: runtime,
        };
        decoder.take_layout()?;
        // SAFETY: messages without argument.
        unsafe {
            let transform = &decoder.transform;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(decoder)
    }

    /// Choose NV12 among what the decoder offers now, and read its layout.
    fn take_layout(&mut self) -> Result<()> {
        for index in 0..32 {
            // SAFETY: reads what stream 0 offers and gives one back as it is.
            // `area` is as long as its length says.
            unsafe {
                let offered = self.transform.GetOutputAvailableType(0, index)?;
                if offered.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                self.transform.SetOutputType(0, &offered, 0)?;
                let size = offered.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (columns, rows) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
                let stride = offered.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0) as usize;
                // The coded size is a multiple of 16: 1080 rows come in 1088.
                // An `MFVideoArea`: two offsets of 4 bytes, then a size.
                let mut area = [0_u8; 16];
                let shown = offered.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None);
                let side = |at: usize, coded: usize| {
                    let bytes = [area[at], area[at + 1], area[at + 2], area[at + 3]];
                    let side = u32::from_le_bytes(bytes) as usize;
                    if shown.is_ok() && (2..=coded).contains(&side) {
                        side & !1
                    } else {
                        coded & !1
                    }
                };
                self.layout = Layout {
                    stride: if stride >= columns { stride } else { columns },
                    rows,
                    width: side(8, columns),
                    height: side(12, rows),
                };
                let info = self.transform.GetOutputStreamInfo(0)?;
                let own = MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32;
                self.room = (info.dwFlags & own == 0).then_some(info.cbSize);
            }
            return Ok(());
        }
        Err(E_FAIL.into())
    }

    /// Decode one access unit; the newest picture it gives, drawn in `spare`.
    pub fn decode(
        &mut self,
        at: f64,
        data: &[u8],
        colors: Colors,
        spare: &mut Vec<u8>,
    ) -> Result<Option<(f64, Frame)>> {
        let sample = sample_of(data, at)?;
        // SAFETY: a sample owned here, for stream 0. Everything it could give
        // was read after the last one, so it takes this one.
        unsafe { self.transform.ProcessInput(0, &sample, 0) }?;
        self.inside.push_back(at);
        let mut newest: Option<(f64, Frame)> = None;
        while let Some(sample) = self.output()? {
            let at = self.inside.pop_front().unwrap_or(at);
            if let Some((_, old)) = newest.take() {
                *spare = old.rgba;
            }
            newest = Some((at, self.picture(&sample, colors, spare)?));
        }
        // Pictures the decoder left out: their times go too.
        while self.inside.len() > 8 {
            self.inside.pop_front();
        }
        Ok(newest)
    }

    /// The next picture the decoder has, if any.
    fn output(&mut self) -> Result<Option<IMFSample>> {
        // The size changes once at a time: a few turns are enough.
        for _ in 0..4 {
            let empty = self.room.map(empty_sample).transpose()?;
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(empty),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            // SAFETY: one buffer for stream 0, valid for the call.
            let result = unsafe {
                self.transform
                    .ProcessOutput(0, &mut buffers, &raw mut status)
            };
            let [MFT_OUTPUT_DATA_BUFFER {
                pSample, pEvents, ..
            }] = buffers;
            drop(ManuallyDrop::into_inner(pEvents));
            let sample = ManuallyDrop::into_inner(pSample);
            match result {
                Ok(()) => return Ok(sample),
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.take_layout()?,
                Err(error) => return Err(error),
            }
        }
        Err(E_FAIL.into())
    }

    fn picture(&self, sample: &IMFSample, colors: Colors, spare: &mut Vec<u8>) -> Result<Frame> {
        let Layout {
            stride,
            rows,
            width,
            height,
        } = self.layout;
        if !fits(width, height) {
            return Err(E_INVALIDARG.into());
        }
        let mut rgba = std::mem::take(spare);
        // SAFETY: `Lock` gives `length` bytes that can be read until
        // `Unlock`, which comes after the last use of `data`.
        let drawn = unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let mut start = std::ptr::null_mut();
            let mut length = 0;
            buffer.Lock(&raw mut start, None, Some(&raw mut length))?;
            let data = if start.is_null() {
                &[]
            } else {
                std::slice::from_raw_parts(start, length as usize)
            };
            let drawn = data.split_at_checked(stride * rows).and_then(|planes| {
                let picture = Nv12 {
                    light: planes.0,
                    color: planes.1,
                    stride,
                };
                to_rgba(&picture, (width, height), colors, &mut rgba)
            });
            buffer.Unlock()?;
            drawn
        };
        drawn.ok_or_else(|| Error::from(E_INVALIDARG))?;
        Ok(Frame {
            width: width as u32,
            height: height as u32,
            rgba,
        })
    }
}

/// A sample with room for `length` bytes.
fn empty_sample(length: u32) -> Result<IMFSample> {
    // SAFETY: calls on objects made here.
    unsafe {
        let sample = MFCreateSample()?;
        sample.AddBuffer(&MFCreateMemoryBuffer(length)?)?;
        Ok(sample)
    }
}

/// `data` in a sample taken at `at` milliseconds.
fn sample_of(data: &[u8], at: f64) -> Result<IMFSample> {
    let length = u32::try_from(data.len()).map_err(|_| Error::from(E_INVALIDARG))?;
    // SAFETY: the buffer is made with room for `length` bytes, and `Lock`
    // gives a pointer to them until `Unlock`.
    unsafe {
        let buffer = MFCreateMemoryBuffer(length)?;
        let mut start = std::ptr::null_mut();
        buffer.Lock(&raw mut start, None, None)?;
        if start.is_null() {
            return Err(E_FAIL.into());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), start, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(length)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime((at * 10_000.0) as i64)?;
        Ok(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = include_bytes!("../../tests/data/red-blue-key.h264");
    const NEXT: &[u8] = include_bytes!("../../tests/data/red-blue-next.h264");

    #[test]
    fn each_picture_comes_out_at_once_with_its_time_and_size() {
        let mut decoder = H264::open().unwrap();
        let mut spare = Vec::new();
        for (at, data) in [(10.0, KEY), (43.0, NEXT), (76.0, KEY), (110.0, NEXT)] {
            let decoded = decoder.decode(at, data, Colors::default(), &mut spare);
            let (time, frame) = decoded.unwrap().expect("a picture, without waiting");
            assert_eq!((time, frame.width, frame.height), (at, 320, 180));
            spare = frame.rgba;
        }
    }
}
