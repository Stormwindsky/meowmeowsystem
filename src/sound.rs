//! WAV (PCM or IMA ADPCM) to NES DPCM (.dmc) at about 16.9 kHz.
const RATE: f64 = 16884.6;
pub const MAX_BYTES: usize = 4081; // hardware limit, about 1.9 s

#[derive(Clone, Copy, PartialEq)]
pub enum Mode { Off, Short, All }

fn le(d: &[u8], at: usize, n: usize) -> usize {
    d.iter().skip(at).take(n).rev().fold(0, |v, &b| v << 8 | b as usize)
}

/// First channel as samples in -32768..32767, plus the sample rate.
fn decode(d: &[u8]) -> Option<(Vec<i32>, f64)> {
    let (mut at, mut format, mut ch, mut rate, mut align, mut bits) = (12, 0, 1, 0, 0, 0);
    while at + 8 <= d.len() {
        let size = le(d, at + 4, 4);
        let body = &d[at + 8..d.len().min(at + 8 + size)];
        if d[at..at + 4] == *b"fmt " {
            (format, ch, rate, align, bits) = (le(body, 0, 2), le(body, 2, 2).max(1), le(body, 4, 4), le(body, 12, 2), le(body, 14, 2));
        }
        if d[at..at + 4] == *b"data" {
            let s: Vec<i32> = match (format, bits) {
                (1, 16) => body.chunks_exact(2 * ch).map(|c| i16::from_le_bytes([c[0], c[1]]) as i32).collect(),
                (1, 8) => body.chunks_exact(ch).map(|c| (c[0] as i32 - 128) << 8).collect(),
                (17, 4) if ch == 1 && align > 4 => adpcm(body, align),
                _ => return None,
            };
            return Some((s, rate as f64));
        }
        at += 8 + size + size % 2;
    }
    None
}

fn adpcm(data: &[u8], align: usize) -> Vec<i32> {
    const INDEX: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
    let mut out = vec![];
    for block in data.chunks(align).filter(|b| b.len() > 4) {
        let mut value = i16::from_le_bytes([block[0], block[1]]) as i32;
        let mut index = (block[2] as i32).min(88);
        out.push(value);
        for n in block[4..].iter().flat_map(|&b| [b & 15, b >> 4]) {
            // standard IMA step table, computed instead of stored
            let step = (0..index).fold(7.0f64, |s, _| s * 1.1).min(32767.0) as i32;
            let mut diff = step >> 3;
            for (bit, shift) in [(4, 0), (2, 1), (1, 2)] { if n & bit != 0 { diff += step >> shift; } }
            value = (value + if n & 8 != 0 { -diff } else { diff }).clamp(-32768, 32767);
            index = (index + INDEX[(n & 7) as usize]).clamp(0, 88);
            out.push(value);
        }
    }
    out
}

/// Returns the DPCM bytes (length 16n+1) and whether the sound had to be cut.
pub fn encode(wav: &[u8]) -> Option<(Vec<u8>, bool)> {
    let (s, rate) = decode(wav)?;
    if s.is_empty() || rate <= 0.0 { return None; }
    let bits = (s.len() as f64 * RATE / rate) as usize;
    let len = (bits / 8).div_ceil(16) * 16 + 1;
    let cut = len > MAX_BYTES;
    let mut level = 64i32;
    let out = (0..len.min(MAX_BYTES)).map(|byte| {
        (0..8).fold(0u8, |acc, bit| {
            let pos = ((byte * 8 + bit) as f64 * rate / RATE) as usize;
            let target = s.get(pos).map_or(64, |v| (v + 32768) >> 9);
            let up = target > level;
            level = (level + if up { 2 } else { -2 }).clamp(0, 127);
            acc | (up as u8) << bit
        })
    }).collect();
    Some((out, cut))
}
