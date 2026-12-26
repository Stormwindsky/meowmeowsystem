# MeowMeowSystem

MeowMeowSystem converts Scratch 3 projects (`.sb3`) into NES ROMs (`.nes`).
It builds a small NES engine for your game, converts the graphics and sounds, and compiles everything with `cc65`.

By Stormwindsky. Licensed under MIT-0 OR 0BSD, at your choice.

## Important notice

- **There is no guarantee that a ROM will work natively on a real NES.**
- **This project has only been tested with the FCEUX emulator.**
- It is experimental: many Scratch games will not behave like the original, and some will not convert at all.

## Installation on Linux Mint

```
sudo apt update
sudo apt install cc65 build-essential curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Close the terminal and open a new one. Rust is installed with `rustup` because the version in the Mint repositories may be too old.

## Installation on Fedora

```
sudo dnf install cargo cc65 gcc
```

## Usage

Open a terminal in the `meowmeowsystem` folder and run:

```
cargo run --release
```

The first build can take a few minutes.

1. Your system file picker opens. Choose a `.sb3` file.
2. Choose your options:
   - **Convert SVG and bitmap images with dithering** (on by default). When off, images are converted with flat colors.
   - **Do not convert sounds** (default).
   - **Short sounds only** (up to 0.5 s), recommended for a real NES.
   - **All sounds** (long sounds are cut at 1.9 s).
3. Click **Create .nes ROM**.

The ROM is created next to your `.sb3` file. Warnings and ignored blocks are listed in the window.

You can also convert from the command line (dithering on, no sounds):

```
cargo run --release -- "example.sb3"
```

## Playing the ROM

Open the `.nes` file in FCEUX.

| NES button | Scratch key |
|---|---|
| D-pad | Arrow keys (also W, A, S, D) |
| A | Space |
| B | Z or X |
| Start | Enter |

## Limitations

- Clones, pen, mouse, lists, size changes and visual effects are not supported.
- Long music cannot be played in full. MP3 files are not supported.
- Large moving costumes are shrunk. Large still sprites are drawn into the background.
- The NES can only show 64 small sprites at once, and 8 per line.
- Up to 6 backdrops are converted.
- Very large projects do not fit in the ROM.
