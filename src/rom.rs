use crate::{Res, Tile};
use serde_json::Value;
use std::ops::Range;

pub struct Rule { button: u8, sprites: Range<usize>, dx: i8, dy: i8 }

/// Finds "key pressed -> change x/y" patterns in a sprite's scripts.
pub fn key_rules(t: &Value, sprites: Range<usize>, rules: &mut Vec<Rule>) {
    let blocks = &t["blocks"];
    for b in blocks.as_object().into_iter().flat_map(|m| m.values()) {
        let (key, mut next) = match b["opcode"].as_str() {
            Some("event_whenkeypressed") => (&b["fields"]["KEY_OPTION"][0], b["next"].as_str()),
            Some("control_if" | "control_if_else") => {
                let c = &blocks[b["inputs"]["CONDITION"][1].as_str().unwrap_or("")];
                if c["opcode"] != "sensing_keypressed" { continue; }
                let menu = &blocks[c["inputs"]["KEY_OPTION"][1].as_str().unwrap_or("")];
                (&menu["fields"]["KEY_OPTION"][0], b["inputs"]["SUBSTACK"][1].as_str())
            }
            _ => continue,
        };
        let button = match key.as_str() {
            Some("up arrow" | "w") => 8, Some("down arrow" | "s") => 4,
            Some("left arrow" | "a") => 2, Some("right arrow" | "d") => 1,
            Some("space") => 128, _ => continue,
        };
        while let Some(id) = next {
            let m = &blocks[id];
            for (op, input, x) in [("motion_changexby", "DX", true), ("motion_changeyby", "DY", false)] {
                if m["opcode"] != op { continue; }
                let Some(v) = literal(m, input) else { continue };
                if v == 0.0 { continue; }
                let d = (v * 8.0 / 15.0).abs().round().clamp(1.0, 127.0).copysign(v) as i8;
                if rules.len() < 32 {
                    rules.push(Rule { button, sprites: sprites.clone(), dx: if x { d } else { 0 }, dy: if x { 0 } else { -d } });
                }
            }
            next = m["next"].as_str();
        }
    }
}

fn literal(b: &Value, input: &str) -> Option<f64> {
    let v = &b["inputs"][input][1][1];
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

/// Screen row of a Scratch y coordinate.
fn row(y: f64) -> u8 { (120.0 - y * 8.0 / 15.0).clamp(0.0, 239.0) as u8 }

/// A sprite that falls forever, restarts at the top and can be caught.
pub struct Faller { pub sprites: Range<usize>, pub catcher_name: String, pub catcher: Range<usize>, center: (u8, u8), speed: u8, top: u8, bottom: u8 }

pub fn faller(t: &Value, sprites: Range<usize>) -> Option<Faller> {
    let blocks = &t["blocks"];
    let all = || blocks.as_object().into_iter().flat_map(|m| m.values());
    let (mut speed, mut top, mut bottom, mut catcher_name) = (0.0, 180.0, -170.0, String::new());
    for b in all() {
        match b["opcode"].as_str() {
            Some("control_forever") => {
                let mut next = b["inputs"]["SUBSTACK"][1].as_str();
                while let Some(id) = next {
                    let m = &blocks[id];
                    if m["opcode"] == "motion_changeyby" { speed -= literal(m, "DY").unwrap_or(0.0).min(0.0); }
                    next = m["next"].as_str();
                }
            }
            Some("motion_sety") => top = literal(b, "Y").unwrap_or(top),
            Some("operator_lt") => bottom = literal(b, "OPERAND2").unwrap_or(bottom),
            Some("sensing_touchingobjectmenu") => catcher_name = b["fields"]["TOUCHINGOBJECTMENU"][0].as_str().unwrap_or("").into(),
            _ => {}
        }
    }
    if speed == 0.0 || sprites.is_empty() { return None; }
    let f = |k: &str| t[k].as_f64().unwrap_or(0.0);
    let center = ((128.0 + f("x") * 8.0 / 15.0) as u8, row(f("y")));
    Some(Faller { sprites, catcher_name, catcher: 0..0, center, speed: (speed * 8.0 / 15.0).round().clamp(1.0, 16.0) as u8, top: row(top), bottom: row(bottom) })
}

/// (left, right, top) tile positions and size of a sprite group.
fn extent(oam: &[u8], r: &Range<usize>) -> (u8, u8, u8, u8) {
    let xs = || r.clone().map(|s| oam[s * 4 + 3]);
    let ys = || r.clone().map(|s| oam[s * 4]);
    let (l, rt) = (xs().min().unwrap_or(0), xs().max().unwrap_or(0));
    let (t, b) = (ys().min().unwrap_or(0), ys().max().unwrap_or(0));
    (l, rt, rt - l + 8, b - t + 8)
}

fn fall_code(c: &mut Vec<u8>, f: &Faller, oam: &[u8]) {
    // pseudo-random byte in $06
    c.extend([0xA5, 6, 0xD0, 2, 0xA9, 0xA5, 0x0A, 0x90, 2, 0x49, 0x1D, 0x85, 6]);
    c.extend([0xA5, 4, 0x18, 0x69, f.speed, 0x85, 4]); // $04 = y, $05 = x
    let mut jumps_to_reset = vec![];
    c.extend([0xC9, f.bottom, 0x90, 3, 0x4C, 0, 0]);
    jumps_to_reset.push(c.len() - 2);
    let mut skips = vec![];
    if !f.catcher.is_empty() {
        let first = f.catcher.start;
        let (_, _, w, h) = extent(oam, &f.catcher);
        let (_, _, fw, fh) = extent(oam, &f.sprites);
        let (l, r, ..) = extent(oam, &f.catcher);
        // catcher center, taken from its first hardware sprite
        let off_x = oam[first * 4 + 3] - ((l as u16 + r as u16) / 2) as u8;
        let ys = f.catcher.clone().map(|s| oam[s * 4] as u16);
        let mid_y = ((ys.clone().min().unwrap() + ys.max().unwrap()) / 2) as u8;
        for (pos, obj, off, limit) in [(3, 5u8, off_x, (w / 2 + fw / 2)), (0, 4, oam[first * 4].wrapping_sub(mid_y), (h / 2 + fh / 2))] {
            let [lo, hi] = ((0x200 + first * 4 + pos) as u16).to_le_bytes();
            c.extend([0xAD, lo, hi, 0x38, 0xE9, off, 0x85, 7, 0xA5, obj, 0x38, 0xE5, 7, 0xB0, 4, 0x49, 0xFF, 0x69, 1, 0xC9, limit, 0x90, 3, 0x4C, 0, 0]);
            skips.push(c.len() - 2);
        }
        // caught: add 1 to the decimal score in $08-$0A
        c.extend([0xE6, 10, 0xA5, 10, 0xC9, 10, 0xD0, 18, 0xA9, 0, 0x85, 10, 0xE6, 9, 0xA5, 9, 0xC9, 10, 0xD0, 6, 0xA9, 0, 0x85, 9, 0xE6, 8]);
    } else {
        c.extend([0x4C, 0, 0]);
        skips.push(c.len() - 2);
    }
    let reset = 0x8000 + c.len() as u16;
    c.extend([0xA9, f.top, 0x85, 4, 0xA5, 6, 0xC9, 24, 0xB0, 2, 0x69, 32, 0xC9, 232, 0x90, 2, 0xE9, 32, 0x85, 5]);
    let draw = 0x8000 + c.len() as u16;
    for at in jumps_to_reset { c[at..at + 2].copy_from_slice(&reset.to_le_bytes()); }
    for at in skips { c[at..at + 2].copy_from_slice(&draw.to_le_bytes()); }
    for s in f.sprites.clone() {
        for (pos, var, center) in [(0, 4u8, f.center.1), (3, 5, f.center.0)] {
            let [lo, hi] = ((0x200 + s * 4 + pos) as u16).to_le_bytes();
            c.extend([0xA5, var, 0x18, 0x69, oam[s * 4 + pos].wrapping_sub(center), 0x8D, lo, hi]);
        }
    }
}

fn chr(tiles: &[Tile]) -> Vec<u8> {
    let mut out = vec![0; 4096];
    for (n, t) in tiles.iter().enumerate() {
        for i in 0..64 {
            for plane in 0..2 { out[n * 16 + plane * 8 + i / 8] |= (t[i] >> plane & 1) << (7 - i % 8); }
        }
    }
    out
}

/// Assembles the whole iNES file: hand-written 6502 code plus data.
pub fn build(pal: &[u8], names: &[u8], oam: &[u8], sprites: &[Tile], bg: &[Tile], rules: &[Rule], fall: Option<&Faller>) -> Res<Vec<u8>> {
    let mut prg = vec![0u8; 0x8000];
    // data lives in the upper 16 KB
    let (pal_at, names_at, oam_at) = (0xC000u16, 0xC100u16, 0xC500u16);
    for (at, d) in [(pal_at, pal), (names_at, names), (oam_at, oam)] {
        let i = (at - 0x8000) as usize;
        prg[i..i + d.len()].copy_from_slice(d);
    }
    let [pl, ph] = pal_at.to_le_bytes();
    let [nl, nh] = names_at.to_le_bytes();
    let [ol, oh] = oam_at.to_le_bytes();
    let mut c: Vec<u8> = vec![
        0x78, 0xD8, 0xA2, 0xFF, 0x9A, 0xA9, 0, 0x8D, 0, 0x20, 0x8D, 1, 0x20, 0x8D, 0x10, 0x40,
        0xA9, 0x40, 0x8D, 0x17, 0x40,
        0x2C, 2, 0x20, 0x10, 0xFB, 0x2C, 2, 0x20, 0x10, 0xFB, // wait two vblanks
        0xA9, 0x3F, 0x8D, 6, 0x20, 0xA9, 0, 0x8D, 6, 0x20, 0xA2, 0, // palettes
        0xBD, pl, ph, 0x8D, 7, 0x20, 0xE8, 0xE0, 32, 0xD0, 0xF5,
        0xA9, 0x20, 0x8D, 6, 0x20, 0xA9, 0, 0x8D, 6, 0x20, // nametable
        0xA9, nl, 0x85, 0, 0xA9, nh, 0x85, 1, 0xA2, 4, 0xA0, 0,
        0xB1, 0, 0x8D, 7, 0x20, 0xC8, 0xD0, 0xF8, 0xE6, 1, 0xCA, 0xD0, 0xF3,
        0xA2, 0, 0xBD, ol, oh, 0x9D, 0, 2, 0xE8, 0xD0, 0xF7, // sprites
        0x2C, 2, 0x20, 0x10, 0xFB, 0xA9, 0, 0x8D, 5, 0x20, 0x8D, 5, 0x20,
        0xA9, 0x90, 0x8D, 0, 0x20, 0xA9, 0x1E, 0x8D, 1, 0x20,
    ];
    let (fx, fy) = fall.map_or((0, 0), |f| (f.center.0, f.top));
    c.extend([0xA9, fy, 0x85, 4, 0xA9, fx, 0x85, 5, 0xA9, 0, 0x85, 8, 0x85, 9, 0x85, 10]);
    let main = 0x8000 + c.len() as u16;
    // two NMIs per step = 30 steps per second, like Scratch
    for _ in 0..2 { c.extend([0xA5, 2, 0xC5, 2, 0xF0, 0xFC]); }
    c.extend([0xA9, 0, 0x8D, 3, 0x20, 0xA9, 2, 0x8D, 0x14, 0x40]); // OAM DMA
    if fall.is_some() {
        c.extend([0xAD, 2, 0x20, 0xA9, 0x20, 0x8D, 6, 0x20, 0xA9, 0x42, 0x8D, 6, 0x20]);
        for digit in 8..11 { c.extend([0xA5, digit, 0x18, 0x69, 246, 0x8D, 7, 0x20]); }
        c.extend([0xA9, 0, 0x8D, 5, 0x20, 0x8D, 5, 0x20, 0xA9, 0x90, 0x8D, 0, 0x20]);
    }
    c.extend([0xA9, 1, 0x8D, 0x16, 0x40, 0xA9, 0, 0x8D, 0x16, 0x40, 0xA2, 8,
        0xAD, 0x16, 0x40, 0x4A, 0x26, 3, 0xCA, 0xD0, 0xF7]); // controller -> $03
    for r in rules {
        let mut body = vec![];
        let (left, right, ..) = extent(oam, &r.sprites);
        if r.dx != 0 && !r.sprites.is_empty() {
            let edge = r.sprites.clone().find(|&s| oam[s * 4 + 3] == if r.dx < 0 { left } else { right }).unwrap();
            let [lo, hi] = ((0x203 + edge * 4) as u16).to_le_bytes();
            let step = r.dx.unsigned_abs();
            let (value, branch) = if r.dx < 0 { (step, 0xB0) } else { (248 - step, 0x90) };
            let end = 0x8000 + (c.len() + 9 + 10 + r.sprites.len() * 9 * (1 + (r.dy != 0) as usize)) as u16;
            let [el, eh] = end.to_le_bytes();
            body.extend([0xAD, lo, hi, 0xC9, value, branch, 3, 0x4C, el, eh]);
        }
        for s in r.sprites.clone() {
            for (offset, d) in [(3, r.dx), (0, r.dy)] {
                if d == 0 { continue; }
                let a = (0x200 + s * 4 + offset) as u16;
                let [lo, hi] = a.to_le_bytes();
                body.extend([0x18, 0xAD, lo, hi, 0x69, d as u8, 0x8D, lo, hi]);
            }
        }
        let end = 0x8000 + (c.len() + 9 + body.len()) as u16;
        let [lo, hi] = end.to_le_bytes();
        c.extend([0xA5, 3, 0x29, r.button, 0xD0, 3, 0x4C, lo, hi]);
        c.extend(body);
    }
    if let Some(f) = fall { fall_code(&mut c, f, oam); }
    let [lo, hi] = main.to_le_bytes();
    c.extend([0x4C, lo, hi]);
    let nmi = 0x8000 + c.len() as u16;
    c.extend([0xE6, 2, 0x40]);
    if c.len() > 0x4000 { return Err("too much movement code".into()); }
    prg[..c.len()].copy_from_slice(&c);
    for (i, v) in [nmi, 0x8000, nmi + 2].iter().enumerate() {
        prg[0x7FFA + i * 2..0x7FFC + i * 2].copy_from_slice(&v.to_le_bytes());
    }
    let mut rom = b"NES\x1a\x02\x01\0\0\0\0\0\0\0\0\0\0".to_vec();
    rom.extend(prg);
    rom.extend(chr(sprites));
    rom.extend(chr(bg));
    Ok(rom)
}
