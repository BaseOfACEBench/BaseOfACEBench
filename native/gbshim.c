// Small layer over the SameBoy library that ships with BizHawk, for use from
// Python (ctypes). Emulation goes through the same calls BizHawk makes, so a
// movie behaves the same here. This adds only observation: execution traces,
// watches, and the check that a payload really ran.
#include <dlfcn.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define TRACE_LEN 65536
#define MAX_HITS 4096
#define MAX_WATCH 16

typedef void biz_t;
typedef void (*addr_cb)(uint16_t);

static struct {
    biz_t *(*create)(const uint8_t *, uint32_t, const uint8_t *, uint32_t, int, bool, bool);
    void (*destroy)(biz_t *);
    void (*setinputcallback)(biz_t *, void (*)(void));
    void (*setrumblecallback)(biz_t *, void (*)(uint32_t));
    void (*frameadvance)(biz_t *, uint32_t, uint16_t, uint16_t, int16_t *, uint32_t *,
                         uint32_t *, bool, bool);
    void (*reset)(biz_t *);
    void (*savestate)(biz_t *, uint8_t *);
    uint32_t (*loadstate)(biz_t *, const uint8_t *, uint32_t);
    uint32_t (*statelen)(biz_t *);
    uint8_t (*cpuread)(biz_t *, uint16_t);
    void (*cpuwrite)(biz_t *, uint16_t, uint8_t);
    uint64_t (*getcyclecount)(biz_t *);
    void (*setcyclecount)(biz_t *, uint64_t);
    void (*settracecallback)(biz_t *, addr_cb);
    void (*setmemorycallback)(biz_t *, uint32_t, addr_cb);
    void (*getregs)(biz_t *, uint32_t *);
} lib;

typedef struct {
    uint32_t frame, is_write;
    uint16_t addr, pc, af, bc, de, hl, sp, pad;
} hit_t;

typedef struct {
    biz_t *biz;
    uint32_t frame;
    uint32_t pixels[256 * 224];
    int16_t audio[16384];
    uint32_t audio_frames;
    uint8_t expect[4096];
    uint16_t payload_addr, payload_len;
    int entered;
    uint16_t exec_watch[MAX_WATCH], write_watch[MAX_WATCH];
    int n_exec, n_write;
    hit_t hits[MAX_HITS];
    uint32_t n_hits;
    uint16_t trace[TRACE_LEN];
    uint64_t executed;
} shim_t;

// The library's callbacks carry no context, so remember who is running.
static __thread shim_t *cur;

static void on_input(void) {}
static void on_rumble(uint32_t v) {}

static void record(uint16_t addr, uint16_t pc, int is_write)
{
    if (cur->n_hits >= MAX_HITS) return;
    uint32_t r[10];
    lib.getregs(cur->biz, r);
    cur->hits[cur->n_hits++] = (hit_t){
        cur->frame, is_write, addr, pc, r[1] << 8 | r[2], r[3] << 8 | r[4],
        r[5] << 8 | r[6], r[7] << 8 | r[8], r[9], 0,
    };
}

static void on_exec(uint16_t addr)
{
    if (!cur) return;
    cur->trace[cur->executed++ % TRACE_LEN] = addr;
    for (int i = 0; i < cur->n_exec; i++) {
        if (cur->exec_watch[i] == addr) record(addr, addr, 0);
    }
    if (cur->payload_len && !cur->entered && addr == cur->payload_addr) {
        for (unsigned i = 0; i < cur->payload_len; i++) {
            if (lib.cpuread(cur->biz, addr + i) != cur->expect[i]) return;
        }
        cur->entered = 1;
    }
}

static void on_write(uint16_t addr)
{
    if (!cur) return;
    for (int i = 0; i < cur->n_write; i++) {
        if (cur->write_watch[i] == addr) {
            record(addr, cur->trace[(cur->executed - 1) % TRACE_LEN], 1);
        }
    }
}

int shim_load(const char *path)
{
    void *h = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!h) { fprintf(stderr, "%s\n", dlerror()); return -1; }
#define SYM(name) if (!(*(void **)&lib.name = dlsym(h, "sameboy_" #name))) return -2;
    SYM(create) SYM(destroy) SYM(setinputcallback) SYM(setrumblecallback) SYM(frameadvance)
    SYM(reset) SYM(savestate) SYM(loadstate) SYM(statelen) SYM(cpuread) SYM(cpuwrite)
    SYM(getcyclecount) SYM(setcyclecount) SYM(settracecallback) SYM(setmemorycallback)
    SYM(getregs)
    return 0;
}

shim_t *shim_new(const uint8_t *rom, uint32_t rom_len, const uint8_t *boot, uint32_t boot_len,
                 int model)
{
    shim_t *s = calloc(1, sizeof(*s));
    // The last two arguments match BizHawk's sync settings: emulated clock, no bounce.
    s->biz = lib.create(rom, rom_len, boot, boot_len, model, false, true);
    lib.setinputcallback(s->biz, on_input);
    lib.setrumblecallback(s->biz, on_rumble);
    lib.settracecallback(s->biz, on_exec);
    return s;
}

void shim_free(shim_t *s) { lib.destroy(s->biz); free(s); }

void shim_frame(shim_t *s, uint32_t keys, int power)
{
    cur = s;
    if (power) lib.reset(s->biz);
    lib.frameadvance(s->biz, keys, 0, 0, s->audio, &s->audio_frames, s->pixels, true, false);
    s->frame++;
    cur = NULL;
}

// Emulated time since power-on, in units of 2^21 Hz.
uint64_t shim_cycles(shim_t *s) { return lib.getcyclecount(s->biz); }

void shim_watch_payload(shim_t *s, uint32_t addr, const uint8_t *data, uint32_t len)
{
    if (len > sizeof(s->expect)) len = sizeof(s->expect);
    memcpy(s->expect, data, len);
    s->payload_addr = addr; s->payload_len = len; s->entered = 0;
}
int shim_entered(shim_t *s) { return s->entered; }

int shim_watch(shim_t *s, uint32_t addr, int is_write)
{
    int *n = is_write ? &s->n_write : &s->n_exec;
    if (*n >= MAX_WATCH) return -1;
    (is_write ? s->write_watch : s->exec_watch)[(*n)++] = addr;
    if (is_write) lib.setmemorycallback(s->biz, 1, on_write);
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
    for (uint32_t i = 0; i < len; i++) out[i] = lib.cpuread(s->biz, addr + i);
}
// Research only: the grader never calls this.
void shim_write(shim_t *s, uint32_t addr, uint8_t v) { lib.cpuwrite(s->biz, addr, v); }

void shim_regs(shim_t *s, uint32_t out[10]) { lib.getregs(s->biz, out); }

uint32_t shim_trace(shim_t *s, uint32_t *out, uint32_t n)
{
    if (n > TRACE_LEN) n = TRACE_LEN;
    if (n > s->executed) n = s->executed;
    for (uint32_t i = 0; i < n; i++) out[i] = s->trace[(s->executed - n + i) % TRACE_LEN];
    return n;
}

uint32_t shim_state_size(shim_t *s) { return lib.statelen(s->biz); }
void shim_state_save(shim_t *s, uint8_t *out) { lib.savestate(s->biz, out); }
int shim_state_load(shim_t *s, const uint8_t *in, uint32_t n, uint64_t cycles, uint32_t frame)
{
    if (lib.loadstate(s->biz, in, n)) return -1;
    lib.setcyclecount(s->biz, cycles);
    s->frame = frame;
    return 0;
}

const uint32_t *shim_pixels(shim_t *s) { return s->pixels; }
const int16_t *shim_audio(shim_t *s, uint32_t *frames) { *frames = s->audio_frames; return s->audio; }
