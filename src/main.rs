mod compile;
mod gui;
mod sound;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
static DITHER: AtomicBool = AtomicBool::new(true);

pub struct Options { pub src: String, pub out: std::path::PathBuf, pub dither: bool, pub sound: sound::Mode }

/// Runs a conversion and returns everything to show the user.
pub fn report(o: &Options) -> String {
    let mut log = vec![];
    if let Err(e) = convert(o, &mut log) { log.push(format!("Error: {e}")); }
    log.join("\n")
}
use resvg::{tiny_skia::{Color, Pixmap, PixmapPaint, Transform}, usvg};
use serde_json::Value;
use std::{io::Read, path::Path};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
pub type Tile = [u8; 64];

const NES: [u32; 64] = [
    0x626262,0x001FB2,0x2404C8,0x5200B2,0x730076,0x800024,0x730B00,0x522800,0x244400,0x005700,0x005C00,0x005324,0x003C76,0,0,0,
    0xABABAB,0x0D57FF,0x4B30FF,0x8A13FF,0xBC08D6,0xD21269,0xC72E00,0x9D5400,0x607B00,0x209800,0x00A300,0x009942,0x007DB4,0,0,0,
    0xFFFFFF,0x53AEFF,0x9085FF,0xD365FF,0xFF57FF,0xFF5DCF,0xFF7757,0xFA9E00,0xBDC700,0x7AE700,0x43F611,0x26EF7E,0x2CD5F6,0x4E4E4E,0,0,
    0xFFFFFF,0xB6E1FF,0xCED1FF,0xE9C3FF,0xFFBCFF,0xFFBDF4,0xFFC6C3,0xFFD59A,0xE9E681,0xCEF481,0xB6FB9A,0xA9FAC3,0xA9F0F4,0xB8B8B8,0,0];

fn dist(a: usize, b: usize) -> u64 {
    [16, 8, 0].iter().zip([3, 4, 2]).map(|(s, w)| {
        let d = (NES[a] >> s & 255) as i64 - (NES[b] >> s & 255) as i64;
        (d * d * w) as u64
    }).sum()
}

fn nearest(r: u8, g: u8, b: u8) -> usize {
    let v = [r as i64, g as i64, b as i64];
    (0..64).filter(|&i| i != 0x0D).min_by_key(|&i| {
        [16, 8, 0].iter().zip(v).map(|(s, c)| (c - (NES[i] >> s & 255) as i64).pow(2)).sum::<i64>()
    }).unwrap()
}

/// Greedy choice: each new color is the one that reduces the total error the most.
fn palette(hist: &[u64; 64], mut pal: Vec<usize>, size: usize) -> Vec<usize> {
    while pal.len() < size {
        let best = (0..64).filter(|&i| i != 0x0D).min_by_key(|&c| {
            (0..64).map(|p| hist[p] * pal.iter().chain([&c]).map(|&q| dist(p, q)).min().unwrap()).sum::<u64>()
        }).unwrap();
        pal.push(best);
    }
    pal
}

fn asset(src: &str, name: &str) -> Res<Vec<u8>> {
    if src.to_lowercase().ends_with(".json") {
        let file = if name == "project.json" { src.into() } else { Path::new(src).with_file_name(name) };
        return Ok(std::fs::read(file)?);
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(src)?)?;
    let mut data = Vec::new();
    zip.by_name(name)?.read_to_end(&mut data)?;
    Ok(data)
}

/// Draws a target's current costume on a 256x240 NES screen (Scratch scaled by 8/15).
fn draw(src: &str, t: &Value, out: &mut Pixmap) -> Res<()> {
    let list = t["costumes"].as_array().ok_or("no costume list")?;
    let current = t["currentCostume"].as_f64().unwrap_or(0.0) as usize;
    let c = list.get(current).or_else(|| list.first()).ok_or("empty costume list")?;
    let name = match (c["md5ext"].as_str(), c["assetId"].as_str(), c["dataFormat"].as_str()) {
        (Some(file), ..) => file.to_string(),
        (None, Some(id), Some(ext)) => format!("{id}.{ext}"),
        _ => return Err("costume has no md5ext or assetId".into()),
    };
    let data = asset(src, &name).map_err(|e| format!("cannot read {name}: {e}"))?;
    let pix = if name.ends_with(".svg") {
        let tree = usvg::Tree::from_data(&data, &usvg::Options::default())?;
        let s = tree.size();
        let mut p = Pixmap::new((s.width().ceil() as u32).clamp(1, 2048), (s.height().ceil() as u32).clamp(1, 2048)).ok_or("bad size")?;
        resvg::render(&tree, Transform::identity(), &mut p.as_mut());
        p
    } else { Pixmap::decode_png(&data)? };
    let f = |v: &Value, d: f64| v.as_f64().unwrap_or(d) as f32;
    let scale = f(&t["size"], 100.0) / 100.0 / f(&c["bitmapResolution"], 1.0);
    let angle = if t["rotationStyle"] == "all around" { f(&t["direction"], 90.0) - 90.0 } else { 0.0 };
    let k = 8.0 / 15.0;
    let tf = Transform::from_translate(-f(&c["rotationCenterX"], 0.0), -f(&c["rotationCenterY"], 0.0))
        .post_scale(scale, scale).post_concat(Transform::from_rotate(angle))
        .post_translate(240.0 + f(&t["x"], 0.0), 180.0 - f(&t["y"], 0.0))
        .post_scale(k, k).post_translate(0.0, 24.0);
    out.draw_pixmap(0, 0, pix.as_ref(), &PixmapPaint::default(), tf, None);
    Ok(())
}

/// NES color of each pixel, None if transparent.
fn colors(p: &Pixmap) -> Vec<Option<usize>> {
    p.pixels().iter().map(|c| (c.alpha() > 127).then(|| { let c = c.demultiply(); nearest(c.red(), c.green(), c.blue()) })).collect()
}

/// Digitized look: ordered (Bayer) dithering of the true colors onto a palette.
/// Ordered dithering repeats every 4 pixels, so identical tiles can still be shared.
fn digitize(p: &Pixmap, pal: &[usize]) -> Vec<Option<u8>> {
    const BAYER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    p.pixels().iter().enumerate().map(|(n, c)| (c.alpha() > 127).then(|| {
        let c = c.demultiply();
        let offset = (BAYER[n / 256 % 4 * 4 + n % 4] * 2 - 15) * if DITHER.load(Relaxed) { 2 } else { 0 };
        let v = [c.red(), c.green(), c.blue()].map(|x| (x as i32 + offset).clamp(0, 255));
        (0..pal.len()).min_by_key(|&i| {
            [16, 8, 0].iter().zip(v).zip([3, 4, 2]).map(|((s, x), w)| (x - (NES[pal[i]] >> s & 255) as i32).pow(2) * w).sum::<i32>()
        }).unwrap() as u8
    })).collect()
}

fn main() {
    // no argument: open the window; with a file: convert from the command line
    let Some(src) = std::env::args().nth(1) else {
        if let Err(e) = gui::start() { eprintln!("Cannot open the window: {e}"); }
        return;
    };
    let out = std::env::args().nth(2).map_or_else(|| Path::new(&src).with_extension("nes"), Into::into);
    println!("{}", report(&Options { src, out, dither: true, sound: sound::Mode::Off }));
}

/// A large sprite that never moves or changes is painted into the background:
/// it keeps its full size and costs no hardware sprites.
fn baked(src: &str, t: &Value, all: &[&Value]) -> bool {
    let ops = |x: &Value| x["blocks"].as_object().into_iter().flat_map(|m| m.values()).filter_map(|b| b["opcode"].as_str()).map(String::from).collect::<Vec<_>>();
    let changes = ["looks_hide", "looks_switchcostumeto", "looks_nextcostume", "motion_changexby", "motion_changeyby", "motion_setx", "motion_sety", "motion_movesteps", "motion_goto", "control_create_clone_of"];
    let touched = all.iter().any(|x| x["blocks"].as_object().into_iter().flat_map(|m| m.values())
        .any(|b| b["fields"]["TOUCHINGOBJECTMENU"][0] == t["name"]));
    if t["visible"] != true || touched || ops(t).iter().any(|o| changes.contains(&o.as_str())) { return false; }
    let mut p = Pixmap::new(256, 240).unwrap();
    if draw(src, t, &mut p).is_err() { return false; }
    let used: Vec<usize> = p.pixels().iter().enumerate().filter(|(_, c)| c.alpha() > 127).map(|(i, _)| i).collect();
    let xs = || used.iter().map(|i| i % 256);
    !used.is_empty() && (xs().max().unwrap() - xs().min().unwrap() > 64 || used[used.len() - 1] / 256 - used[0] / 256 > 64)
}

fn bytes<T: std::fmt::Display>(v: &[T]) -> String { v.iter().map(|b| format!("{b},")).collect() }

fn convert(o: &Options, log: &mut Vec<String>) -> Res<()> {
    let src = &o.src;
    let out = std::path::absolute(&o.out)?;
    DITHER.store(o.dither, Relaxed);
    let json: Value = serde_json::from_slice(&asset(src, "project.json")?)?;
    let mut targets: Vec<&Value> = json["targets"].as_array().ok_or("no targets")?.iter().collect();
    targets.sort_by_key(|t| (t["isStage"] != true, t["layerOrder"].as_i64()));

    // Backdrops: one shared 4-color palette and tile set (246 tiles + 10 digits)
    let count = targets[0]["costumes"].as_array().map_or(1, |a| a.len()).clamp(1, 6);
    let mut screens = vec![];
    let fixed: Vec<bool> = targets.iter().enumerate().map(|(i, t)| i > 0 && baked(src, t, &targets)).collect();
    let mut hist = [0u64; 64];
    for k in 0..count {
        let mut stage = targets[0].clone();
        stage["currentCostume"] = k.into();
        let mut screen = Pixmap::new(256, 240).unwrap();
        screen.fill(Color::WHITE);
        if let Err(e) = draw(src, &stage, &mut screen) { log.push(format!("Warning: backdrop skipped: {e}")); }
        for (t, _) in targets.iter().zip(&fixed).filter(|(_, f)| **f) {
            if let Err(e) = draw(src, t, &mut screen) { log.push(format!("Warning: sprite skipped: {e}")); }
        }
        colors(&screen).iter().flatten().for_each(|&c| hist[c] += 1);
        screens.push(screen);
    }
    let bg = palette(&hist, vec![], 4);
    let mut bg_tiles: Vec<Tile> = vec![];
    let mut maps = String::new();
    for (k, screen) in screens.iter().enumerate() {
        let dithered = digitize(screen, &bg);
        let mut names: Vec<u8> = (0..960).map(|n| {
            let tile: Tile = std::array::from_fn(|i| dithered[(n / 32 * 8 + i / 8) * 256 + n % 32 * 8 + i % 8].unwrap_or(0));
            let diff = |t: &Tile| tile.iter().zip(t).map(|(&a, &b)| dist(bg[a as usize], bg[b as usize])).sum::<u64>();
            match bg_tiles.iter().position(|t| *t == tile) {
                Some(i) => i as u8,
                None if bg_tiles.len() < 246 => { bg_tiles.push(tile); (bg_tiles.len() - 1) as u8 }
                None => (0..246).min_by_key(|&i| diff(&bg_tiles[i])).unwrap() as u8,
            }
        }).collect();
        names.resize(1024, 0);
        maps += &format!("static const unsigned char map{k}[] = {{{}}};\n", bytes(&names));
    }
    maps += &format!("static const unsigned char *const maps[] = {{{}}};\n", (0..count).map(|k| format!("map{k},")).collect::<String>());
    let light = |i: &usize| dist(bg[*i], 0x0F);
    let ink = (0..4).min_by_key(light).unwrap() as u8;
    let paper = (0..4).max_by_key(light).unwrap() as u8;
    bg_tiles.resize(246, [0; 64]);
    for font in [0o75557u16, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717] {
        bg_tiles.push(std::array::from_fn(|i| {
            let (x, y) = (i % 8, i / 8);
            if (1..7).contains(&x) && (1..6).contains(&y) && font >> (14 - ((y - 1) * 3 + (x - 1) / 2)) & 1 == 1 { ink } else { paper }
        }));
    }

    // Sprites: every costume becomes a list of hardware sprites around its center.
    // Costumes are shrunk to `limit` pixels; a smaller limit is tried if tiles run out.
    let (mut tiles, mut pals) = (Vec::<Tile>::new(), Vec::<Vec<usize>>::new());
    let (mut data, mut table, mut first, mut init) = (String::new(), String::new(), vec![], String::new());
    let mut total = 0;
    for limit in [64, 48, 32, 24, 16] {
        (tiles, pals, data, table, first, total) = Default::default();
        let mut full = false;
        for (number, t) in targets.iter().enumerate().skip(1) {
            first.push(total);
            for k in 0..t["costumes"].as_array().map_or(0, |a| a.len()) {
                let mut centered = (*t).clone();
                (centered["x"], centered["y"], centered["currentCostume"]) = (0.into(), 0.into(), k.into());
                let mut size = centered["size"].as_f64().unwrap_or(100.0);
                let (mut px, mut x0, mut x1, mut y0, mut y1) = (vec![], 128, 128, 120, 120);
                let mut pix = Pixmap::new(256, 240).unwrap();
                for _ in 0..6 {
                    centered["size"] = size.into();
                    pix.fill(Color::TRANSPARENT);
                    if let Err(e) = draw(src, &centered, &mut pix) { log.push(format!("Warning: costume skipped: {e}")); }
                    px = colors(&pix);
                    let used: Vec<(i32, i32)> = (0..px.len()).filter(|&i| px[i].is_some()).map(|i| ((i % 256) as i32, (i / 256) as i32)).collect();
                    if used.is_empty() { break; }
                    (x0, x1) = (used.iter().map(|u| u.0).min().unwrap(), used.iter().map(|u| u.0).max().unwrap());
                    (y0, y1) = (used.iter().map(|u| u.1).min().unwrap(), used.iter().map(|u| u.1).max().unwrap());
                    let big = (x1 - x0).max(y1 - y0) + 1;
                    if big <= limit { break; }
                    size *= (limit - 1) as f64 / big as f64;
                }
                if fixed[number] { px.iter_mut().for_each(|p| *p = None); pix.fill(Color::TRANSPARENT); (x0, x1, y0, y1) = (128, 128, 120, 120); }
                let mut hist = [0u64; 64];
                px.iter().flatten().for_each(|&c| hist[c] += 1);
                let slot = if pals.len() < 4 { pals.push(palette(&hist, vec![], 3)); pals.len() - 1 } else {
                    (0..4).min_by_key(|&q| (0..64).map(|c| hist[c] * pals[q].iter().map(|&n| dist(c, n)).min().unwrap()).sum::<u64>()).unwrap()
                };
                let dithered = digitize(&pix, &pals[slot]);
                let mut meta: Vec<i32> = vec![];
                for y in (y0..=y1).step_by(8) {
                    for x in (x0..=x1).step_by(8) {
                        let tile: Tile = std::array::from_fn(|i| {
                            let (a, b) = (x + i as i32 % 8, y + i as i32 / 8);
                            if a > 255 || b > 239 { return 0; }
                            dithered[(b * 256 + a) as usize].map_or(0, |c| c + 1)
                        });
                        if tile == [0; 64] { continue; }
                        let id = tiles.iter().position(|o| *o == tile).or_else(|| (tiles.len() < 256).then(|| { tiles.push(tile); tiles.len() - 1 }));
                        let Some(id) = id else { full = true; continue };
                        // tile numbers above 127 are stored as signed bytes
                        meta.extend([y - 120, id as u8 as i8 as i32, slot as i32, x - 128]);
                    }
                }
                data += &format!("static const signed char m{total}[] = {{{}0}};\n", bytes(&meta));
                table += &format!("{{{},{},{},m{total}}},", meta.len() / 4, (x1 - x0) * 15 / 16, (y1 - y0) * 15 / 16);
                total += 1;
            }
        }
        if !full {
            if limit < 64 { log.push(format!("Costumes shrunk to {limit} pixels to fit in the NES")); }
            break;
        }
    }
    for (s, t) in targets.iter().skip(1).enumerate() {
        let f = |k: &str| t[k].as_f64().unwrap_or(0.0).round() as i32;
        init += &format!("sprite[{s}].dir = {}; ", t["direction"].as_f64().unwrap_or(90.0).round() as i32);
        init += &format!("sprite[{s}].x = {}; sprite[{s}].y = {}; sprite[{s}].costume = {}; sprite[{s}].visible = {};\n",
            f("x"), f("y"), f("currentCostume"), (t["visible"] == true && !fixed[s + 1]) as u8);
    }

    // Sounds: DPCM samples must sit in $C000-$FFFF, on 64-byte boundaries
    let (mut dmc, mut found, mut placed) = (Vec::<u8>::new(), vec![], std::collections::HashMap::new());
    for (t, target) in targets.iter().enumerate() {
        for snd in target["sounds"].as_array().into_iter().flatten() {
            if o.sound == sound::Mode::Off { break; }
            let (name, file) = (snd["name"].as_str().unwrap_or(""), snd["md5ext"].as_str().unwrap_or(""));
            if !placed.contains_key(file) {
                let Some((data, cut)) = asset(src, file).ok().and_then(|d| sound::encode(&d)) else { log.push(format!("Sound skipped (unsupported format): {name}")); continue };
                if o.sound == sound::Mode::Short && (cut || data.len() > 1057) { continue; }
                let size = data.len().div_ceil(64) * 64;
                if dmc.len() + size > 0x3000 { log.push(format!("Sound skipped (ROM full): {name}")); continue; }
                if cut { log.push(format!("Sound cut to 1.9 s: {name}")); }
                placed.insert(file, (dmc.len(), data.len()));
                dmc.extend(&data);
                dmc.resize(dmc.len().div_ceil(64) * 64, 0x55);
            }
            found.push((t, name.to_string(), placed[file]));
        }
    }
    let code_size = (0x7FFA - dmc.len()) & !63;
    let mut compiler = compile::Compiler::new(&targets);
    for (t, name, (at, len)) in found {
        let address = ((0x8000 + code_size + at - 0xC000) / 64) as u8;
        compiler.sounds.insert((t, name), (address, ((len - 1) / 16) as u8, (len * 8 * 30 / 16885 + 1) as u32));
    }
    let scripts = compiler.scripts();
    for t in &targets {
        for (id, v) in t["variables"].as_object().into_iter().flatten() {
            let value = v[1].as_f64().or_else(|| v[1].as_str()?.parse().ok()).unwrap_or(0.0) as i32;
            let n = compiler.var(id);
            init += &format!("var[{n}] = {value};\n");
        }
    }
    init += &format!("backdrop = {};\n", (targets[0]["currentCostume"].as_u64().unwrap_or(0) as usize).min(count - 1));
    let mut monitors = String::new();
    let shown = json["monitors"].as_array().into_iter().flatten().filter(|m| m["visible"] == true && m["opcode"] == "data_variable");
    for (row, m) in shown.take(3).enumerate() {
        let n = compiler.var(m["id"].as_str().unwrap_or(""));
        monitors += &format!("number({row}, var[{n}]);\n");
    }
    let mut palettes = vec![0x0F; 32];
    for i in 0..4 { palettes[i] = bg[i]; }
    palettes[16] = bg[0];
    for (s, p) in pals.iter().enumerate() { for i in 0..3 { palettes[17 + s * 4 + i] = p[i]; } }

    let n = first.len().max(1);
    let header = format!("#define SPRITES {}\nstatic Sprite sprite[{n}];\nstatic int var[{}];\n{data}static const Costume costumes[] = {{{table}{{0,0,0,0}}}};\n\
        static const unsigned char first[] = {{{}0}};\nstatic const unsigned char palettes[] = {{{}}};\n{maps}\
        static int touching(unsigned char a, unsigned char b);\n{scripts}static void init(void) {{\n{init}start();\n}}\nstatic void monitors(void) {{\n{monitors}}}\n",
        first.len(), compiler.vars.len().max(1), bytes(&first), bytes(&palettes));

    // Build the ROM with cc65
    let dir = std::env::temp_dir().join(format!("meowmeow-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("engine.c"), include_str!("engine.c"))?;
    std::fs::write(dir.join("game.h"), header)?;
    let mut chr = vec![0u8; 8192];
    for (table, list) in [(0, &tiles), (4096, &bg_tiles)] {
        for (n, t) in list.iter().enumerate() {
            for i in 0..64 {
                for plane in 0..2 { chr[table + n * 16 + plane * 8 + i / 8] |= (t[i] >> plane & 1) << (7 - i % 8); }
            }
        }
    }
    std::fs::write(dir.join("chr.bin"), chr)?;
    std::fs::write(dir.join("nes.cfg"), linker_config(code_size))?;
    std::fs::write(dir.join("dmc.bin"), &dmc)?;
    std::fs::write(dir.join("chr.s"), ".segment \"TILES\"\n.incbin \"chr.bin\"\n.segment \"DMC\"\n.incbin \"dmc.bin\"\n")?;
    let status = std::process::Command::new("cl65").current_dir(&dir)
        .args(["-t", "nes", "-C", "nes.cfg", "-Os", "-o"]).arg(&out).args(["engine.c", "chr.s"]).output()
        .map_err(|_| "cl65 not found: install it with 'sudo apt install cc65' (Mint) or 'sudo dnf install cc65' (Fedora)")?;
    if !status.status.success() {
        let text = String::from_utf8_lossy(&status.stderr);
        let errors: Vec<&str> = text.lines().filter(|l| l.contains("Error") || l.contains("overflow")).take(5).collect();
        return Err(format!("cc65 failed (try fewer sounds if the ROM is too big):\n{}", errors.join("\n")).into());
    }
    std::fs::remove_dir_all(&dir)?;
    if !compiler.skipped.is_empty() { log.push(format!("Not supported (ignored): {:?}", compiler.skipped)); }
    log.push(format!("ROM written: {}", out.display()));
    Ok(())
}

fn linker_config(code_size: usize) -> String {
    let base = include_str!("nes.cfg");
    let old = "start = $8000, size = $7FFA, fill = yes, define = yes;";
    let new = format!("start = $8000, size = ${code_size:04X}, fill = yes, define = yes;\n    DMC: file = %O, start = ${:04X}, size = ${:04X}, fill = yes;", 0x8000 + code_size, 0x7FFA - code_size);
    base.replacen(old, &new, 1).replacen("CHARS:    load", "DMC: load = DMC, type = ro, optional = yes;\n    CHARS:    load", 1)
}
