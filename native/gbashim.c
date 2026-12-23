// The Game Boy Advance counterpart of gbshim.c, over BizHawk's mGBA library.
#include <dlfcn.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define TRACE_LEN 65536
#define MAX_HITS 4096
#define MAX_WATCH 16
#define RTC_START 1262304000  // 2010-01-01, BizHawk's default for movies.

typedef void biz_t;
typedef struct {
    int savetype, hardware;
    uint32_t idle_loop;
    bool vba_bug_compat, detect_pokemon_romhacks;
} override_t;
typedef struct { uint8_t *bios, *wram, *iwram, *mmio, *palram, *vram, *oam, *rom, *sram; } areas_t;

static struct {
    biz_t *(*Create)(const void *, const void *, uint32_t, const override_t *, bool);
    void (*Destroy)(biz_t *);
    void (*Reset)(biz_t *);
    bool (*Advance)(biz_t *, uint16_t, uint32_t *, uint32_t *, int16_t *, int64_t,
                    int16_t, int16_t, int16_t, uint8_t, uint32_t *);
    void (*SetPalette)(biz_t *, const uint32_t *);
    void (*GetMemoryAreas)(biz_t *, areas_t *);
    bool (*StartGetState)(biz_t *, void **, uint32_t *);
    void (*FinishGetState)(void *, void *, uint32_t);
    bool (*PutState)(biz_t *, const void *, uint32_t);
    void (*GetRegisters)(biz_t *, uint32_t *);
    void (*SetInputCallback)(biz_t *, void (*)(void));
    void (*SetRumbleCallback)(biz_t *, void (*)(int));
    void (*SetExecCallback)(biz_t *, void (*)(uint32_t));
    void (*SetMemCallback)(biz_t *, void (*)(uint32_t, int, uint32_t, uint32_t));
    int64_t (*SetWatchpoint)(biz_t *, uint32_t, int);
} lib;

typedef struct { uint32_t frame, is_write, addr, regs[17]; } hit_t;

typedef struct {
    biz_t *biz;
    uint32_t frame, rom_len;
    uint64_t cycles;
    uint32_t pixels[240 * 160];
    int16_t audio[4096];
    uint32_t audio_frames;
    uint8_t expect[4096];
    uint32_t payload_addr, payload_len;
    int entered;
    uint32_t exec_watch[MAX_WATCH];
    int n_exec, n_write, tracing;
    hit_t hits[MAX_HITS];
    uint32_t n_hits;
    uint32_t trace[TRACE_LEN];
    uint64_t executed;
    void *state;
    uint32_t state_len;
} shim_t;

static __thread shim_t *cur;

static void on_input(void) {}
static void on_rumble(int v) {}

// Memory without side effects: never goes through the emulated bus.
static uint8_t *at(shim_t *s, uint32_t addr)
{
    areas_t a;
    lib.GetMemoryAreas(s->biz, &a);
    uint32_t off = addr & 0xFFFFFF;
    switch (addr >> 24) {
    case 0x0: return off < 0x4000 ? a.bios + off : NULL;
    case 0x2: return a.wram + (off & 0x3FFFF);
    case 0x3: return a.iwram + (off & 0x7FFF);
    case 0x4: return off < 0x400 ? a.mmio + off : NULL;
    case 0x5: return a.palram + (off & 0x3FF);
    case 0x6: off &= 0x1FFFF; return a.vram + (off < 0x18000 ? off : off - 0x8000);
    case 0x7: return a.oam + (off & 0x3FF);
    case 0x8: case 0x9: case 0xA: case 0xB: case 0xC: case 0xD:
        off = addr & 0x1FFFFFF; return off < s->rom_len ? a.rom + off : NULL;
    case 0xE: return off < 0x10000 ? a.sram + off : NULL;
    }
    return NULL;
}

static void record(uint32_t addr, int is_write)
{
    if (cur->n_hits >= MAX_HITS) return;
    hit_t *h = &cur->hits[cur->n_hits++];
    uint32_t r[18];
    lib.GetRegisters(cur->biz, r);
    h->frame = cur->frame; h->is_write = is_write; h->addr = addr;
    memcpy(h->regs, r, sizeof(h->regs));
}

static void on_exec(uint32_t addr)
{
    if (!cur) return;
    cur->trace[cur->executed++ % TRACE_LEN] = addr;
    for (int i = 0; i < cur->n_exec; i++) {
        if (cur->exec_watch[i] == addr) record(addr, 0);
    }
    if (cur->payload_len && !cur->entered && addr == cur->payload_addr) {
        for (uint32_t i = 0; i < cur->payload_len; i++) {
            uint8_t *p = at(cur, addr + i);
            if (!p || *p != cur->expect[i]) return;
        }
        uint32_t r[18];
        lib.GetRegisters(cur->biz, r);
        if (!(r[16] & 0x20)) cur->entered = 1;  // The payload is ARM code, not Thumb.
    }
}

static void on_write(uint32_t addr, int type, uint32_t old, uint32_t new)
{
    if (cur) record(addr, 1);
}

int shim_load(const char *path)
{
    void *h = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!h) { fprintf(stderr, "%s\n", dlerror()); return -1; }
#define SYM(name) if (!(*(void **)&lib.name = dlsym(h, "Biz" #name))) return -2;
    SYM(Create) SYM(Destroy) SYM(Reset) SYM(Advance) SYM(SetPalette) SYM(GetMemoryAreas)
    SYM(StartGetState) SYM(FinishGetState) SYM(PutState) SYM(GetRegisters)
    SYM(SetInputCallback) SYM(SetRumbleCallback) SYM(SetExecCallback) SYM(SetMemCallback)
    SYM(SetWatchpoint)
    return 0;
}

shim_t *shim_new(const uint8_t *rom, uint32_t rom_len, const uint8_t *bios, uint32_t bios_len,
                 int model)
{
    if (bios_len != 0x4000) return NULL;
    // BizHawk's defaults: detect save type and cartridge hardware, no idle loop
    // skipping. The BIOS intro always runs, as it does for any BizHawk movie.
    const override_t defaults = {-1, 128 | 256 | 512 | 1024 | 2048, 0xFFFFFFFF, false, true};
    biz_t *biz = lib.Create(bios, rom, rom_len, &defaults, false);
    if (!biz) return NULL;
    shim_t *s = calloc(1, sizeof(*s));
    s->biz = biz; s->rom_len = rom_len;
    lib.SetInputCallback(biz, on_input);  // The library calls these unconditionally.
    lib.SetRumbleCallback(biz, on_rumble);
    uint32_t *palette = malloc(65536 * sizeof(*palette));
    for (uint32_t i = 0; i < 65536; i++) {
        uint32_t r = i & 31, g = i >> 5 & 31, b = i >> 10 & 31;
        palette[i] = 0xFF000000 | (r << 3 | r >> 2) << 16 | (g << 3 | g >> 2) << 8 | (b << 3 | b >> 2);
    }
    lib.SetPalette(biz, palette);
    free(palette);
    return s;
}

void shim_free(shim_t *s) { lib.Destroy(s->biz); free(s); }

void shim_frame(shim_t *s, uint32_t keys, int power)
{
    cur = s;
    if (power) lib.Reset(s->biz);
    uint32_t cycles = 0;
    lib.Advance(s->biz, keys, s->pixels, &s->audio_frames, s->audio,
                RTC_START + (int64_t)(s->cycles >> 24), 0, 0, 0, 255, &cycles);
    s->cycles += cycles;
    s->frame++;
    cur = NULL;
}

// Emulated time since power-on, in units of 2^24 Hz.
uint64_t shim_cycles(shim_t *s) { return s->cycles; }

// Following every instruction is slow, so do it only when something needs it.
static void update_exec(shim_t *s)
{
    lib.SetExecCallback(s->biz, s->tracing || s->n_exec || s->payload_len ? on_exec : NULL);
}

void shim_set_tracing(shim_t *s, int on) { s->tracing = on; update_exec(s); }

void shim_watch_payload(shim_t *s, uint32_t addr, const uint8_t *data, uint32_t len)
{
    if (len > sizeof(s->expect)) len = sizeof(s->expect);
    memcpy(s->expect, data, len);
    s->payload_addr = addr; s->payload_len = len; s->entered = 0;
    update_exec(s);
}
int shim_entered(shim_t *s) { return s->entered; }

int shim_watch(shim_t *s, uint32_t addr, int is_write)
{
    if (is_write) {
        if (s->n_write >= MAX_WATCH) return -1;
        s->n_write++;
        lib.SetMemCallback(s->biz, on_write);
        return lib.SetWatchpoint(s->biz, addr, 1) < 0 ? -1 : 0;
    }
    if (s->n_exec >= MAX_WATCH) return -1;
    s->exec_watch[s->n_exec++] = addr;
    update_exec(s);
    return 0;
}

uint32_t shim_hits(shim_t *s, hit_t *out)
{
    uint32_t n = s->n_hits;
    memcpy(out, s->hits, n * sizeof(hit_t));
    s->n_hits = 0;
    return n;
}

void shim_read(shim_t *s, uint32_t addr, uint8_t *out, uint32_t len)
{
    for (uint32_t i = 0; i < len; i++) {
        uint8_t *p = at(s, addr + i);
        out[i] = p ? *p : 0;
    }
}
// Research only: the grader never calls this.
void shim_write(shim_t *s, uint32_t addr, uint8_t v)
{
    uint8_t *p = at(s, addr);
    if (p) *p = v;
}

void shim_regs(shim_t *s, uint32_t out[18]) { lib.GetRegisters(s->biz, out); }

uint32_t shim_trace(shim_t *s, uint32_t *out, uint32_t n)
{
    if (n > TRACE_LEN) n = TRACE_LEN;
    if (n > s->executed) n = s->executed;
    for (uint32_t i = 0; i < n; i++) out[i] = s->trace[(s->executed - n + i) % TRACE_LEN];
    return n;
}

// Must be followed by shim_state_save, which releases the state.
uint32_t shim_state_size(shim_t *s)
{
    return lib.StartGetState(s->biz, &s->state, &s->state_len) ? s->state_len : 0;
}
void shim_state_save(shim_t *s, uint8_t *out) { lib.FinishGetState(s->state, out, s->state_len); }
int shim_state_load(shim_t *s, const uint8_t *in, uint32_t n, uint64_t cycles, uint32_t frame)
{
    if (!lib.PutState(s->biz, in, n)) return -1;
    s->cycles = cycles;
    s->frame = frame;
    return 0;
}

const uint32_t *shim_pixels(shim_t *s) { return s->pixels; }
const int16_t *shim_audio(shim_t *s, uint32_t *frames) { *frames = s->audio_frames; return s->audio; }
