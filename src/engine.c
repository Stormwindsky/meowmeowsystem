/* MeowMeowSystem NES runtime. game.h holds the data and the translated scripts. */
#include <nes.h>
#include <stdlib.h>
#define OAM ((unsigned char*)0x0200)

typedef struct { int x, y, dir; unsigned char costume, visible; } Sprite;
typedef struct { unsigned char count, hw, hh; const signed char *tiles; } Costume;

static unsigned char pad, old_pad, backdrop, shown;
/* sine times 64, every 15 degrees */
static const signed char sine[24] = {0,17,32,45,55,62,64,62,55,45,32,17,0,-17,-32,-45,-55,-62,-64,-62,-55,-45,-32,-17};
static int sin64(int deg) { deg %= 360; if (deg < 0) deg += 360; return sine[((deg + 7) / 15) % 24]; }
static void play(unsigned char address, unsigned char length) {
    APU.status = 0x0F;
    *(unsigned char*)0x4010 = 0x0C;
    *(unsigned char*)0x4012 = address;
    *(unsigned char*)0x4013 = length;
    APU.status = 0x1F;
}
static unsigned char read_pad(void) {
    unsigned char i, v = 0;
    JOYPAD[0] = 1; JOYPAD[0] = 0;
    for (i = 0; i < 8; ++i) v = (v << 1) | (JOYPAD[0] & 1);
    return v;
}
static int dv(int a, int b) { return b ? a / b : 0; }
static int md(int a, int b) { return b ? a % b : 0; }
static void move_x(unsigned char s, int d);
static void move_y(unsigned char s, int d);
static int rnd(int a, int b) {
    int t;
    if (a > b) { t = a; a = b; b = t; }
    return a + rand() % (b - a + 1);
}
static void number(unsigned char row, int v);
#include "game.h"

static void move_x(unsigned char s, int d) {
    int v = sprite[s].x + d;
    sprite[s].x = v > 240 ? 240 : v < -240 ? -240 : v;
}
static void move_y(unsigned char s, int d) {
    int v = sprite[s].y + d;
    sprite[s].y = v > 200 ? 200 : v < -200 ? -200 : v;
}

static int touching(unsigned char a, unsigned char b) {
    const Costume *p = &costumes[first[a] + sprite[a].costume], *q = &costumes[first[b] + sprite[b].costume];
    if (!sprite[a].visible || !sprite[b].visible) return 0;
    return abs(sprite[a].x - sprite[b].x) < p->hw + q->hw && abs(sprite[a].y - sprite[b].y) < p->hh + q->hh;
}

static void draw(void) {
    unsigned char s, i, n = 0;
    const Costume *c;
    const signed char *t;
    int x, y, px, py;
    for (s = SPRITES; s-- > 0;) {
        if (!sprite[s].visible) continue;
        c = &costumes[first[s] + sprite[s].costume];
        x = 128 + sprite[s].x * 8 / 15;
        y = 120 - sprite[s].y * 8 / 15;
        t = c->tiles;
        for (i = 0; i < c->count && n < 64; ++i, t += 4) {
            px = x + t[3];
            py = y + t[0] - 1;
            if (px < 0 || px > 248 || py < 0 || py > 232) continue;
            OAM[n * 4] = py; OAM[n * 4 + 1] = t[1]; OAM[n * 4 + 2] = t[2]; OAM[n * 4 + 3] = px;
            ++n;
        }
    }
    for (; n < 64; ++n) OAM[n * 4] = 0xFF;
}

static void number(unsigned char row, int v) {
    unsigned int u = v < 0 ? 0 : v;
    PPU.vram.address = 0x20; PPU.vram.address = 0x42 + row * 32;
    PPU.vram.data = 246 + u / 100 % 10; PPU.vram.data = 246 + u / 10 % 10; PPU.vram.data = 246 + u % 10;
}

static void upload(unsigned int at, const unsigned char *d, unsigned int n) {
    PPU.vram.address = at >> 8; PPU.vram.address = at & 0xFF;
    while (n--) PPU.vram.data = *d++;
}

void main(void) {
    unsigned char i;
    PPU.control = 0; PPU.mask = 0;
    waitvsync(); waitvsync();
    upload(0x3F00, palettes, 32);
    init();
    shown = backdrop;
    upload(0x2000, maps[shown], 1024);
    PPU.control = 0x90;
    for (;;) {
        old_pad = pad;
        do { pad = read_pad(); } while (pad != read_pad());
        rand();
        scripts();
        draw();
        waitvsync(); waitvsync(); /* 30 steps per second, like Scratch */
        PPU.mask = 0x1E;
        APU.sprite.dma = 2;
        if (backdrop != shown) {
            /* redraw the whole screen with rendering and NMI off */
            PPU.control = 0; PPU.mask = 0;
            shown = backdrop;
            upload(0x2000, maps[shown], 1024);
        }
        monitors();
        PPU.vram.address = 0; PPU.vram.address = 0;
        PPU.scroll = 0; PPU.scroll = 0;
        PPU.control = 0x90;
    }
}
