//! FIT files, Garmin's compact binary format: rides written as activities
//! (which Strava, intervals.icu, TrainingPeaks and Garmin Connect read
//! best), and workouts and courses read from other apps.
//!
//! A file is a header, then messages, then a checksum. Each kind of message
//! is described once by a definition (its fields' numbers, sizes and types)
//! and then written as plain values. Field numbers follow the FIT profile.

use crate::ride::Sample;
use chrono::{DateTime, Utc};

/// FIT times count seconds from 1989-12-31 00:00 UTC.
const FIT_EPOCH: i64 = 631_065_600;

/// Base types.
const ENUM: u8 = 0x00;
const UINT8: u8 = 0x02;
const UINT16: u8 = 0x84;
const UINT32: u8 = 0x86;
const UINT32Z: u8 = 0x8C;

/// Global message numbers.
const FILE_ID: u16 = 0;
const SESSION: u16 = 18;
const LAP: u16 = 19;
const RECORD: u16 = 20;
const EVENT: u16 = 21;
const ACTIVITY: u16 = 34;

fn fit_time(t: DateTime<Utc>) -> u32 {
    (t.timestamp() - FIT_EPOCH).max(0) as u32
}

/// The FIT checksum (CRC-16 with the profile's nibble table).
pub fn crc(data: &[u8]) -> u16 {
    const TABLE: [u16; 16] = [
        0x0000, 0xCC01, 0xD801, 0x1400, 0xF001, 0x3C00, 0x2800, 0xE401, 0xA001, 0x6C00, 0x7800,
        0xB401, 0x5000, 0x9C01, 0x8801, 0x4400,
    ];
    let mut crc = 0u16;
    for &byte in data {
        for nibble in [byte & 0x0F, byte >> 4] {
            let tmp = TABLE[(crc & 0x0F) as usize];
            crc = ((crc >> 4) & 0x0FFF) ^ tmp ^ TABLE[nibble as usize];
        }
    }
    crc
}

/// A field value; `None` is written as the type's "invalid" marker.
#[derive(Clone, Copy)]
enum V {
    U8(Option<u8>),
    U16(Option<u16>),
    U32(Option<u32>),
}

/// One field of a message: (field number, base type).
type Field = (u8, u8);

struct Writer {
    body: Vec<u8>,
}

impl Writer {
    fn define(&mut self, local: u8, global: u16, fields: &[Field]) {
        self.body.push(0x40 | local);
        self.body.push(0); // reserved
        self.body.push(0); // little-endian values
        self.body.extend(global.to_le_bytes());
        self.body.push(fields.len() as u8);
        for &(num, ty) in fields {
            let size = match ty {
                ENUM | UINT8 => 1,
                UINT16 => 2,
                _ => 4,
            };
            self.body.extend([num, size, ty]);
        }
    }

    fn data(&mut self, local: u8, values: &[V]) {
        self.body.push(local);
        for v in values {
            match *v {
                V::U8(x) => self.body.push(x.unwrap_or(0xFF)),
                V::U16(x) => self.body.extend(x.unwrap_or(0xFFFF).to_le_bytes()),
                V::U32(x) => self.body.extend(x.unwrap_or(0xFFFF_FFFF).to_le_bytes()),
            }
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.body.len() + 16);
        out.push(14); // header size
        out.push(0x20); // protocol 2.0
        out.extend(2132u16.to_le_bytes()); // profile 21.32
        out.extend((self.body.len() as u32).to_le_bytes());
        out.extend(b".FIT");
        let header_crc = crc(&out);
        out.extend(header_crc.to_le_bytes());
        out.extend(&self.body);
        let file_crc = crc(&out);
        out.extend(file_crc.to_le_bytes());
        out
    }
}

/// Totals over some samples, for laps and the session.
struct Totals {
    start: u32,
    end: u32,
    /// Wall-clock and moving seconds, in thousandths.
    elapsed: u32,
    timer: u32,
    distance: u32,
    avg_power: Option<u16>,
    max_power: Option<u16>,
    avg_hr: Option<u8>,
    max_hr: Option<u8>,
    avg_cadence: Option<u8>,
    ascent: u16,
    work: u32,
}

/// Totals for `s`; distance counts from `from` metres (where the previous
/// lap ended), so the laps add up to the whole ride.
fn totals(s: &[Sample], from: Option<f64>) -> Totals {
    let first = s.first();
    let last = s.last();
    let start = first.map(|x| fit_time(x.time)).unwrap_or(0);
    let end = last.map(|x| fit_time(x.time)).unwrap_or(start);
    let mean = |v: Vec<f32>| (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32);
    let hrs: Vec<f32> = s.iter().filter_map(|x| x.hr).filter(|h| *h > 0.0).collect();
    let cads: Vec<f32> = s
        .iter()
        .filter_map(|x| x.cadence)
        .filter(|c| *c > 0.0)
        .collect();
    let power: Vec<f32> = s.iter().map(|x| x.power).collect();
    let ascent: f64 = s
        .windows(2)
        .map(|w| w[1].ele - w[0].ele)
        .filter(|c| *c > 0.0 && *c < 5.0)
        .sum();
    let distance = match (first, last) {
        (Some(a), Some(b)) => (b.distance - from.unwrap_or(a.distance)).max(0.0),
        _ => 0.0,
    };
    Totals {
        start,
        end,
        elapsed: (end - start + 1) * 1000,
        timer: s.len() as u32 * 1000,
        distance: (distance * 100.0).round() as u32,
        avg_power: mean(power.clone()).map(|p| p.round() as u16),
        max_power: power
            .iter()
            .cloned()
            .reduce(f32::max)
            .map(|p| p.round() as u16),
        avg_hr: mean(hrs.clone()).map(|h| h.round() as u8),
        max_hr: hrs
            .iter()
            .cloned()
            .reduce(f32::max)
            .map(|h| h.round() as u8),
        avg_cadence: mean(cads).map(|c| c.round() as u8),
        ascent: ascent.round() as u16,
        work: power.iter().sum::<f32>().round() as u32,
    }
}

/// A FIT activity: one record a second, a lap from each index in
/// `lap_starts` (the first must be 0), and the ride's normalized power.
pub fn activity(samples: &[Sample], lap_starts: &[usize], np: f32) -> Vec<u8> {
    let mut w = Writer { body: Vec::new() };
    let all = totals(samples, None);

    // File id: an activity, made by a development (unregistered) app.
    w.define(
        0,
        FILE_ID,
        &[
            (0, ENUM),
            (1, UINT16),
            (2, UINT16),
            (3, UINT32Z),
            (4, UINT32),
        ],
    );
    w.data(
        0,
        &[
            V::U8(Some(4)),
            V::U16(Some(255)),
            V::U16(Some(1)),
            V::U32(Some(all.start.max(1))),
            V::U32(Some(all.start)),
        ],
    );

    // Timer start and stop events, with a pause wherever the clock stopped.
    w.define(1, EVENT, &[(253, UINT32), (0, ENUM), (1, ENUM)]);
    let event = |w: &mut Writer, t: u32, kind: u8| {
        w.data(1, &[V::U32(Some(t)), V::U8(Some(0)), V::U8(Some(kind))])
    };
    const START: u8 = 0;
    const STOP: u8 = 1;
    const STOP_ALL: u8 = 4;

    // Records: time, distance (cm), speed (mm/s), altitude ((m + 500) × 5),
    // heart rate, cadence, power.
    w.define(
        2,
        RECORD,
        &[
            (253, UINT32),
            (5, UINT32),
            (6, UINT16),
            (2, UINT16),
            (3, UINT8),
            (4, UINT8),
            (7, UINT16),
        ],
    );
    event(&mut w, all.start, START);
    let mut prev: Option<u32> = None;
    for s in samples {
        let t = fit_time(s.time);
        if let Some(p) = prev {
            if t > p + 2 {
                event(&mut w, p, STOP);
                event(&mut w, t, START);
            }
        }
        prev = Some(t);
        let rate = |v: Option<f32>| v.filter(|v| *v > 0.0).map(|v| v.round().min(254.0) as u8);
        w.data(
            2,
            &[
                V::U32(Some(t)),
                V::U32(Some((s.distance * 100.0).round().max(0.0) as u32)),
                V::U16(Some((s.speed * 1000.0).round().clamp(0.0, 65534.0) as u16)),
                V::U16(Some(
                    ((s.ele + 500.0) * 5.0).round().clamp(0.0, 65534.0) as u16
                )),
                V::U8(rate(s.hr)),
                V::U8(rate(s.cadence)),
                V::U16(Some(s.power.round().clamp(0.0, 65534.0) as u16)),
            ],
        );
    }
    event(&mut w, all.end, STOP_ALL);

    // Laps.
    w.define(
        3,
        LAP,
        &[
            (253, UINT32),
            (254, UINT16),
            (2, UINT32),
            (7, UINT32),
            (8, UINT32),
            (9, UINT32),
            (19, UINT16),
            (20, UINT16),
            (15, UINT8),
            (16, UINT8),
            (17, UINT8),
            (21, UINT16),
            (0, ENUM),
            (1, ENUM),
            (24, ENUM),
            (25, ENUM),
        ],
    );
    let mut starts: Vec<usize> = lap_starts
        .iter()
        .copied()
        .filter(|&i| i < samples.len())
        .collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    for (k, &a) in starts.iter().enumerate() {
        let b = starts.get(k + 1).copied().unwrap_or(samples.len());
        let lap = totals(
            &samples[a..b],
            a.checked_sub(1).map(|i| samples[i].distance),
        );
        w.data(
            3,
            &[
                V::U32(Some(lap.end)),
                V::U16(Some(k as u16)),
                V::U32(Some(lap.start)),
                V::U32(Some(lap.elapsed)),
                V::U32(Some(lap.timer)),
                V::U32(Some(lap.distance)),
                V::U16(lap.avg_power),
                V::U16(lap.max_power),
                V::U8(lap.avg_hr),
                V::U8(lap.max_hr),
                V::U8(lap.avg_cadence),
                V::U16(Some(lap.ascent)),
                V::U8(Some(9)), // lap
                V::U8(Some(1)), // stop
                V::U8(Some(0)), // manual
                V::U8(Some(2)), // cycling
            ],
        );
    }

    // The session: a virtual ride on an indoor trainer.
    w.define(
        4,
        SESSION,
        &[
            (253, UINT32),
            (254, UINT16),
            (2, UINT32),
            (7, UINT32),
            (8, UINT32),
            (9, UINT32),
            (5, ENUM),
            (6, ENUM),
            (20, UINT16),
            (21, UINT16),
            (34, UINT16),
            (16, UINT8),
            (17, UINT8),
            (18, UINT8),
            (22, UINT16),
            (48, UINT32),
            (25, UINT16),
            (26, UINT16),
            (0, ENUM),
            (1, ENUM),
            (28, ENUM),
        ],
    );
    w.data(
        4,
        &[
            V::U32(Some(all.end)),
            V::U16(Some(0)),
            V::U32(Some(all.start)),
            V::U32(Some(all.elapsed)),
            V::U32(Some(all.timer)),
            V::U32(Some(all.distance)),
            V::U8(Some(2)),  // cycling
            V::U8(Some(58)), // virtual activity
            V::U16(all.avg_power),
            V::U16(all.max_power),
            V::U16((np > 0.0).then(|| np.round() as u16)),
            V::U8(all.avg_hr),
            V::U8(all.max_hr),
            V::U8(all.avg_cadence),
            V::U16(Some(all.ascent)),
            V::U32(Some(all.work)),
            V::U16(Some(0)),
            V::U16(Some(starts.len() as u16)),
            V::U8(Some(8)), // session
            V::U8(Some(1)), // stop
            V::U8(Some(0)), // activity end
        ],
    );

    // The activity, with the local time of its end.
    let offset = chrono::Local::now().offset().local_minus_utc() as i64;
    w.define(
        5,
        ACTIVITY,
        &[
            (253, UINT32),
            (0, UINT32),
            (1, UINT16),
            (2, ENUM),
            (3, ENUM),
            (4, ENUM),
            (5, UINT32),
        ],
    );
    w.data(
        5,
        &[
            V::U32(Some(all.end)),
            V::U32(Some(all.timer)),
            V::U16(Some(1)),
            V::U8(Some(0)),  // manual
            V::U8(Some(26)), // activity
            V::U8(Some(1)),  // stop
            V::U32(Some((all.end as i64 + offset).max(0) as u32)),
        ],
    );
    w.finish()
}

// ---------------------------------------------------------------------------
// Reading: workouts and courses made elsewhere (Garmin Connect, TrainingPeaks,
// intervals.icu, Komoot, RideWithGPS…).

/// One field of a message read from a file: its number, base type, the
/// bytes as written and whether they are big-endian.
#[derive(Debug, Clone)]
pub struct ReadField {
    pub num: u8,
    pub ty: u8,
    pub bytes: Vec<u8>,
    pub big_endian: bool,
}

/// A data message read from a file: its global number and its fields.
#[derive(Debug, Clone)]
pub struct Message {
    pub global: u16,
    pub fields: Vec<ReadField>,
}

/// Bytes in one value of a base type.
fn base_size(ty: u8) -> usize {
    match ty & 0x1F {
        3 | 4 | 11 => 2,
        5 | 6 | 8 | 12 => 4,
        9 | 14..=16 => 8,
        _ => 1,
    }
}

impl Message {
    fn field(&self, num: u8) -> Option<&ReadField> {
        self.fields.iter().find(|f| f.num == num)
    }

    /// The raw bits of a field's first value, and its size in bytes.
    fn bits(&self, num: u8) -> Option<(u64, usize, u8)> {
        let f = self.field(num)?;
        let n = base_size(f.ty);
        let b = f.bytes.get(..n)?;
        let mut v = 0u64;
        for i in 0..n {
            let byte = if f.big_endian { b[i] } else { b[n - 1 - i] };
            v = (v << 8) | byte as u64;
        }
        Some((v, n, f.ty & 0x1F))
    }

    /// A whole-number field, `None` when it holds the type's "invalid"
    /// marker (or is missing).
    pub fn int(&self, num: u8) -> Option<i64> {
        let (v, n, ty) = self.bits(num)?;
        let bits = n as u32 * 8;
        match ty {
            // Signed: sint8, sint16, sint32, sint64.
            1 | 3 | 5 | 14 => {
                let max = (1u64 << (bits - 1)) - 1;
                if v == max {
                    return None;
                }
                let shift = 64 - bits;
                Some(((v << shift) as i64) >> shift)
            }
            // Unsigned with 0 as invalid: uint8z, uint16z, uint32z, uint64z.
            10..=12 | 16 => (v != 0).then_some(v as i64),
            // Strings, floats and bytes are not whole numbers.
            7 | 8 | 9 | 13 => None,
            _ => {
                let max = if bits == 64 {
                    u64::MAX
                } else {
                    (1u64 << bits) - 1
                };
                (v != max).then_some(v as i64)
            }
        }
    }

    /// A string field (up to its first zero byte), `None` if empty.
    pub fn text(&self, num: u8) -> Option<String> {
        let f = self.field(num)?;
        if f.ty & 0x1F != 7 {
            return None;
        }
        let end = f
            .bytes
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(f.bytes.len());
        let s = String::from_utf8_lossy(&f.bytes[..end]).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// A message's layout, from its definition.
#[derive(Clone)]
struct Layout {
    global: u16,
    big_endian: bool,
    /// (field number, size in bytes, base type); developer fields have
    /// number 255 and are skipped.
    fields: Vec<(u8, usize, u8)>,
}

/// Read every data message of a FIT file (or of several chained one after
/// another). The checksum is not checked: some apps write none.
pub fn read(data: &[u8]) -> anyhow::Result<Vec<Message>> {
    use anyhow::{bail, ensure, Context};
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 12 <= data.len() {
        let header = data[at] as usize;
        ensure!(
            header >= 12 && data.get(at + 8..at + 12) == Some(b".FIT".as_slice()),
            "not a FIT file"
        );
        let size = u32::from_le_bytes(data[at + 4..at + 8].try_into()?) as usize;
        let start = at + header;
        // A file cut short is read as far as it goes.
        let end = (start + size).min(data.len());
        let mut layouts: [Option<Layout>; 16] = Default::default();
        let mut i = start;
        while i < end {
            let h = data[i];
            i += 1;
            if h & 0x80 == 0 && h & 0x40 != 0 {
                // Definition message.
                let local = (h & 0x0F) as usize;
                let dev = h & 0x20 != 0;
                let fixed = data.get(i..i + 5).context("file ends in a definition")?;
                let big_endian = fixed[1] == 1;
                let global = if big_endian {
                    u16::from_be_bytes([fixed[2], fixed[3]])
                } else {
                    u16::from_le_bytes([fixed[2], fixed[3]])
                };
                let n = fixed[4] as usize;
                i += 5;
                let mut fields = Vec::with_capacity(n);
                for _ in 0..n {
                    let f = data.get(i..i + 3).context("file ends in a definition")?;
                    fields.push((f[0], f[1] as usize, f[2]));
                    i += 3;
                }
                if dev {
                    let nd = *data.get(i).context("file ends in a definition")? as usize;
                    i += 1;
                    for _ in 0..nd {
                        let f = data.get(i..i + 3).context("file ends in a definition")?;
                        fields.push((255, f[1] as usize, 0x0D));
                        i += 3;
                    }
                }
                layouts[local] = Some(Layout {
                    global,
                    big_endian,
                    fields,
                });
            } else {
                // Data message (a compressed-timestamp header names its
                // local message in bits 5-6).
                let local = if h & 0x80 != 0 {
                    ((h >> 5) & 0x03) as usize
                } else {
                    (h & 0x0F) as usize
                };
                let Some(layout) = layouts[local].clone() else {
                    bail!("a message comes before its definition");
                };
                let mut fields = Vec::with_capacity(layout.fields.len());
                for &(num, len, ty) in &layout.fields {
                    let Some(bytes) = data.get(i..i + len) else {
                        // Cut short: keep what was read whole.
                        return Ok(out);
                    };
                    i += len;
                    if num != 255 {
                        fields.push(ReadField {
                            num,
                            ty,
                            bytes: bytes.to_vec(),
                            big_endian: layout.big_endian,
                        });
                    }
                }
                out.push(Message {
                    global: layout.global,
                    fields,
                });
            }
        }
        at = end + 2; // the file's checksum
    }
    ensure!(!out.is_empty(), "the FIT file holds no messages");
    Ok(out)
}

/// What a FIT file is, from its file id: 4 activity, 5 workout, 6 course.
pub fn file_type(messages: &[Message]) -> Option<i64> {
    messages
        .iter()
        .find(|m| m.global == FILE_ID)
        .and_then(|m| m.int(0))
}

/// Writing FIT files of any messages, for tests of reading them.
#[cfg(test)]
pub mod test_file {
    /// A field: (number, base type, value bytes).
    pub type F = (u8, u8, Vec<u8>);

    pub fn u8f(num: u8, v: u8) -> F {
        (num, super::ENUM, vec![v])
    }
    pub fn u16f(num: u8, v: u16) -> F {
        (num, super::UINT16, v.to_le_bytes().to_vec())
    }
    pub fn u32f(num: u8, v: u32) -> F {
        (num, super::UINT32, v.to_le_bytes().to_vec())
    }
    pub fn i32f(num: u8, v: i32) -> F {
        (num, 0x85, v.to_le_bytes().to_vec())
    }
    pub fn text(num: u8, s: &str) -> F {
        let mut b = s.as_bytes().to_vec();
        b.push(0);
        (num, 0x07, b)
    }

    /// A file of `messages` (global number, fields), each defined afresh.
    pub fn file(messages: &[(u16, Vec<F>)]) -> Vec<u8> {
        let mut w = super::Writer { body: Vec::new() };
        for (global, fields) in messages {
            w.body.extend([0x40, 0, 0]);
            w.body.extend(global.to_le_bytes());
            w.body.push(fields.len() as u8);
            for (num, ty, bytes) in fields {
                w.body.extend([*num, bytes.len() as u8, *ty]);
            }
            w.body.push(0);
            for (_, _, bytes) in fields {
                w.body.extend(bytes);
            }
        }
        w.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    pub fn samples(n: usize) -> Vec<Sample> {
        let t0 = Utc.with_ymd_and_hms(2026, 11, 15, 8, 0, 0).unwrap();
        (0..n)
            .map(|i| Sample {
                time: t0 + chrono::Duration::seconds(i as i64),
                elapsed: i as f32,
                power: 200.0 + (i % 10) as f32,
                cadence: Some(90.0),
                hr: (i > 5).then_some(140.0),
                speed: 9.0,
                distance: i as f64 * 9.0,
                ele: 100.0 + i as f64 * 0.1,
            })
            .collect()
    }

    #[test]
    fn checksum_matches_the_fit_sdk() {
        // The SDK's algorithm on a known header: CRC over the first 12 bytes.
        assert_eq!(crc(b""), 0);
        assert_eq!(crc(b"123456789"), 0xBB3D);
    }

    #[test]
    fn a_file_has_a_valid_header_and_checksum() {
        let f = activity(&samples(120), &[0, 60], 205.0);
        assert_eq!(f[0], 14);
        assert_eq!(&f[8..12], b".FIT");
        let size = u32::from_le_bytes(f[4..8].try_into().unwrap()) as usize;
        assert_eq!(f.len(), 14 + size + 2);
        assert_eq!(crc(&f[..12]), u16::from_le_bytes([f[12], f[13]]));
        // The checksum over everything, its own two bytes included, is 0.
        assert_eq!(crc(&f), 0);
    }

    #[test]
    fn laps_add_up_to_the_ride() {
        let s = samples(120);
        let whole = totals(&s, None).distance;
        let a = totals(&s[..60], None).distance;
        let b = totals(&s[60..], Some(s[59].distance)).distance;
        assert_eq!(a + b, whole);
    }

    #[test]
    fn reads_back_what_it_writes() {
        let f = activity(&samples(30), &[0], 200.0);
        let m = read(&f).unwrap();
        assert_eq!(file_type(&m), Some(4));
        let records: Vec<_> = m.iter().filter(|m| m.global == RECORD).collect();
        assert_eq!(records.len(), 30);
        // A field written as "invalid" reads as missing.
        assert_eq!(records[0].int(3), None);
        assert_eq!(records[10].int(3), Some(140));
    }

    #[test]
    fn reads_signed_values_text_and_big_endian_files() {
        use test_file::*;
        let mut f = file(&[
            (0, vec![u8f(0, 6)]),
            (20, vec![i32f(0, -123_456), i32f(1, 0x7FFF_FFFF)]),
            (31, vec![text(5, "Col du Test")]),
        ]);
        let m = read(&f).unwrap();
        assert_eq!(file_type(&m), Some(6));
        assert_eq!(m[1].int(0), Some(-123_456));
        assert_eq!(m[1].int(1), None, "0x7FFFFFFF marks a missing value");
        assert_eq!(m[2].text(5).as_deref(), Some("Col du Test"));
        // The same record written big-endian.
        let be = [
            0x40, 0, 1, 0, 20, 1, 0, 4, 0x85, // definition
            0, 0xFF, 0xFE, 0x1D, 0xC0, // -123,456
        ];
        f.truncate(14);
        f[4..8].copy_from_slice(&(be.len() as u32).to_le_bytes());
        f.extend(be);
        f.extend([0, 0]);
        let m = read(&f).unwrap();
        assert_eq!(m[0].int(0), Some(-123_456));
    }

    #[test]
    fn rejects_what_is_not_a_fit_file() {
        assert!(read(b"<?xml version=\"1.0\"?><gpx></gpx>").is_err());
        assert!(read(b"").is_err());
    }
}
