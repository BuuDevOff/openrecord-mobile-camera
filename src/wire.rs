//! What the phone sends: the body of a request is a row of records, each a
//! head of 16 bytes and its bytes. Numbers are little-endian.
//!
//! | Bytes | |
//! |---|---|
//! | 0 | the kind: 1 a JPEG picture, 2 H.264, 3 sound |
//! | 1 | for H.264: 1 a key picture, 2 full range, 4 the colours of BT.601 |
//! | 2, 3 | for sound: samples per second, divided by 25 |
//! | 4 to 7 | how many bytes follow |
//! | 8 to 15 | when it was taken, a 64-bit float: milliseconds of our clock |

/// Largest body of a request.
pub const MAX_BODY: usize = 12 * 1024 * 1024;

pub const HEAD: usize = 16;

/// How the colours of an H.264 picture are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Colors {
    pub full_range: bool,
    pub bt601: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Record<'a> {
    Jpeg {
        at: f64,
        data: &'a [u8],
    },
    /// One access unit, with start codes.
    H264 {
        at: f64,
        key: bool,
        colors: Colors,
        data: &'a [u8],
    },
    /// One channel of 16-bit samples.
    Sound {
        rate: u32,
        data: &'a [u8],
    },
}

/// The records of `body`, up to the first that is broken.
pub fn records(mut body: &[u8]) -> impl Iterator<Item = Record<'_>> {
    std::iter::from_fn(move || {
        let (head, rest) = body.split_first_chunk::<HEAD>()?;
        let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        let data = rest.get(..usize::try_from(length).ok()?)?;
        body = &rest[data.len()..];
        let mut at = [0; 8];
        at.copy_from_slice(&head[8..]);
        let at = f64::from_le_bytes(at);
        let flag = |bit: u8| head[1] & bit != 0;
        match head[0] {
            1 => Some(Record::Jpeg { at, data }),
            2 => Some(Record::H264 {
                at,
                key: flag(1),
                colors: Colors {
                    full_range: flag(2),
                    bt601: flag(4),
                },
                data,
            }),
            3 => Some(Record::Sound {
                rate: u32::from(u16::from_le_bytes([head[2], head[3]])) * 25,
                data,
            }),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: u8, flags: u8, extra: u16, at: f64, data: &[u8]) -> Vec<u8> {
        let mut out = vec![kind, flags];
        out.extend(extra.to_le_bytes());
        out.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn records_are_read_in_order_up_to_a_broken_one() {
        let mut body = record(1, 0, 0, 1.5, b"jpeg");
        body.extend(record(2, 5, 0, 2.0, b"unit"));
        body.extend(record(3, 0, 1920, 0.0, b"abcd"));
        let cut = body.len();
        body.extend(record(1, 0, 0, 3.0, b"cut short"));
        body.pop();
        let all: Vec<Record> = records(&body).collect();
        let colors = Colors {
            full_range: false,
            bt601: true,
        };
        assert_eq!(
            all,
            [
                Record::Jpeg {
                    at: 1.5,
                    data: b"jpeg"
                },
                Record::H264 {
                    at: 2.0,
                    key: true,
                    colors,
                    data: b"unit"
                },
                Record::Sound {
                    rate: 48_000,
                    data: b"abcd"
                },
            ]
        );
        assert_eq!(records(&body[..cut]).count(), 3);
        assert_eq!(records(&record(9, 0, 0, 0.0, b"")).count(), 0);
        assert_eq!(records(b"").count(), 0);
    }
}
