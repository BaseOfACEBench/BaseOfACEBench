// The Genesis counterpart of gbashim.c, over BizHawk's Genesis Plus GX core.
//
// BizHawk ships this core in "Waterbox" form: a program that runs inside a host
// library, which gives it the same memory layout and starting state every time. The
// host is what this file talks to. Its interface is described in BizHawk's
// WaterboxHostNative.cs, and the core's in GPGX.cs and LibGPGX.cs.
#include <dlfcn.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define TRACE_LEN 65536
#define MAX_HITS 4096
#define MAX_WATCH 16
#define WIDTH 320
#define HEIGHT 224
#define N_REGS 18  // d0-d7, a0-a7, pc, sr
#define FRAME_CLOCKS (3420 * 262)  // Of the 53.693175 MHz master clock, for NTSC.
#define KEY_RESET 0x100

typedef struct { char error[1024]; uintptr_t data; } ret_t;
typedef struct { size_t sbrk, sealed, invisible, plain, mmap; } layout_t;
typedef intptr_t (*reader_t)(void *, uint8_t *, size_t);
typedef int32_t (*writer_t)(void *, const uint8_t *, size_t);

static struct {
    void (*create_host)(const layout_t *, const char *, reader_t, void *, ret_t *);
    void (*destroy_host)(void *, ret_t *);
    void (*activate_host)(void *, ret_t *);
    void (*deactivate_host)(void *, ret_t *);
    void (*get_proc_addr)(void *, const char *, ret_t *);
    void (*get_callback_addr)(void *, void *, size_t, ret_t *);
    void (*seal)(void *, ret_t *);
    void (*save_state)(void *, writer_t, void *, ret_t *);
    void (*load_state)(void *, reader_t, void *, ret_t *);
    void (*set_always_evict_blocks)(uint8_t);
} wbx;
static uint8_t *core;
static size_t core_len;

typedef struct {
    uint32_t backdrop;
    int32_t region, force_vdp;
    uint16_t low_pass_range;
    int16_t low_freq, high_freq, low_gain, mid_gain, high_gain;
    uint8_t filter, port_a, port_b, six_button, force_sram, sms_fm, genesis_fm;
    uint8_t sprites_on_top, load_bios, overscan, gg_extra;
} settings_t;
typedef struct {
    uint8_t system[2], dev[8];
    uint16_t pad[8];
    int16_t analog[16];
    int32_t x, y;
} input_t;
typedef struct { uint32_t value; const char *name; } reg_t;

typedef struct { uint32_t frame, is_write, addr, regs[N_REGS]; } hit_t;
typedef struct { uint8_t *data; size_t len, cap, at; } buffer_t;

typedef struct {
    void *host;
    struct {
        int32_t (*init)(const char *, void *, settings_t *);
        void (*advance)(void);
        void (*reset)(int32_t);
        int32_t (*get_control)(input_t *, int32_t);
        int32_t (*put_control)(input_t *, int32_t);
        void (*get_video)(int32_t *, int32_t *, int32_t *, void **);
        void (*get_audio)(int32_t *, void **);
        const char *(*get_memdom)(int32_t, void **, int32_t *);
        uint8_t (*peek_m68k_bus)(uint32_t);
        void (*write_m68k_bus)(uint32_t, uint32_t);
        int32_t (*getregs)(reg_t *);
        void (*set_mem_callback)(void *, void *, void *);
        void (*set_draw_mask)(int32_t);
        void (*set_sprite_limit_enabled)(int32_t);
        void (*invalidate_pattern_cache)(void);
    } fn;
    void *exec_thunk, *write_thunk;
    const uint8_t *ram;  // Only readable while the host is active.
    uint8_t *rom;
    uint32_t rom_len;
    input_t input;
    buffer_t state;
    uint32_t frame;
    uint64_t frames;
    uint32_t pixels[WIDTH * HEIGHT];
    int16_t audio[4096];
    uint32_t audio_frames;
    uint8_t expect[4096];
    uint32_t payload_addr, payload_len;
    int entered;
    uint32_t exec_watch[MAX_WATCH], write_watch[MAX_WATCH];
    int n_exec, n_write, tracing;
    hit_t hits[MAX_HITS];
    uint32_t n_hits;
    uint32_t trace[TRACE_LEN];
    uint64_t executed;
} shim_t;

static __thread shim_t *cur;

static int errors = 2;  // Where to report problems.

static int failed(const ret_t *r)
{
    if (!r->error[0]) return 0;
    dprintf(errors, "%s\n", r->error);
    return 1;
}
#define CALL(r, name, ...) (memset(&(r), 0, sizeof(r)), wbx.name(__VA_ARGS__, &(r)), failed(&(r)))

static void enter(shim_t *s) { ret_t r; if (CALL(r, activate_host, s->host)) abort(); }
static void leave(shim_t *s) { ret_t r; if (CALL(r, deactivate_host, s->host)) abort(); }

static intptr_t buffer_read(void *user, uint8_t *out, size_t n)
{
    buffer_t *b = user;
    if (n > b->len - b->at) n = b->len - b->at;
    memcpy(out, b->data + b->at, n);
    b->at += n;
    return n;
}
static int32_t buffer_write(void *user, const uint8_t *in, size_t n)
{
    buffer_t *b = user;
    if (b->len + n > b->cap) {
        b->cap = (b->len + n) * 2;
        uint8_t *bigger = realloc(b->data, b->cap);
        if (!bigger) return -1;
        b->data = bigger;
    }
    memcpy(b->data + b->len, in, n);
    b->len += n;
    return 0;
}

// Work RAM is 64 KiB, repeated from $E00000 to $FFFFFF. Name it as $FFxxxx.
static uint32_t canonical(uint32_t addr)
{
    addr &= 0xFFFFFF;
    return addr >= 0xE00000 ? addr | 0xFF0000 : addr;
}
static uint8_t ram_byte(shim_t *s, uint32_t addr) { return s->ram[(addr & 0xFFFF) ^ 1]; }

static void registers(shim_t *s, uint32_t *out)
{
    reg_t r[64];
    s->fn.getregs(r);  // a0-a7, d0-d7, pc, sr, ...
    for (int i = 0; i < 8; i++) { out[i] = r[8 + i].value; out[8 + i] = r[i].value; }
    out[16] = r[16].value & 0xFFFFFF;
    out[17] = r[17].value;
}

static void record(uint32_t addr, int is_write)
{
    if (cur->n_hits >= MAX_HITS) return;
    hit_t *h = &cur->hits[cur->n_hits++];
    h->frame = cur->frame; h->is_write = is_write; h->addr = addr;
    registers(cur, h->regs);
}

// Before each instruction of the 68000.
static uint32_t on_exec(uint32_t addr, uint32_t value)
{
    addr = canonical(addr);
    cur->trace[cur->executed++ % TRACE_LEN] = addr;
    for (int i = 0; i < cur->n_exec; i++) {
        if (cur->exec_watch[i] == addr) record(addr, 0);
    }
    if (cur->payload_len && !cur->entered && addr == cur->payload_addr) {
        for (uint32_t i = 0; i < cur->payload_len; i++) {
            if (ram_byte(cur, addr + i) != cur->expect[i]) return value;
        }
        cur->entered = 1;
    }
    return value;
}

// Before each write by the 68000. The core doesn't say how many bytes are written.
static uint32_t on_write(uint32_t addr, uint32_t value)
{
    addr = canonical(addr);
    for (int i = 0; i < cur->n_write; i++) {
        if (cur->write_watch[i] - addr < 4) { record(addr, 1); break; }
    }
    return value;
}

static int32_t load_file(const char *name, uint8_t *out, int32_t max)
{
    if (strcmp(name, "PRIMARY_ROM") || cur->rom_len > (uint32_t)max) return 0;
    memcpy(out, cur->rom, cur->rom_len);
    return cur->rom_len;
}

// Following every instruction is slow, so do it only when something needs it.
static void set_callbacks(shim_t *s)
{
    s->fn.set_mem_callback(NULL, s->n_write ? s->write_thunk : NULL,
                           s->tracing || s->n_exec || s->payload_len ? s->exec_thunk : NULL);
}

// Start the core as BizHawk does. Every setting here must match bk2.py.
static int start_core(shim_t *s)
{
    static const layout_t layout = {512 << 10, 4096 << 10, 4096 << 10, 4096 << 10, 1024 << 10};
    ret_t r;
    buffer_t wbx_file = {core, core_len, core_len, 0};
    if (CALL(r, create_host, &layout, "gpgx.wbx", buffer_read, &wbx_file)) return -1;
    s->host = (void *)r.data;
    enter(s);
#define SYM(name) if (CALL(r, get_proc_addr, s->host, "gpgx_" #name) || !r.data) goto fail; \
                  *(void **)&s->fn.name = (void *)r.data;
    SYM(init) SYM(advance) SYM(reset) SYM(get_control) SYM(put_control) SYM(get_video) SYM(get_audio)
    SYM(get_memdom) SYM(peek_m68k_bus) SYM(write_m68k_bus) SYM(getregs) SYM(set_mem_callback)
    SYM(set_draw_mask) SYM(set_sprite_limit_enabled) SYM(invalidate_pattern_cache)
#undef SYM
    void *thunks[3], *callbacks[3] = {load_file, on_exec, on_write};
    for (int i = 0; i < 3; i++) {
        if (CALL(r, get_callback_addr, s->host, callbacks[i], i)) goto fail;
        thunks[i] = (void *)r.data;
    }
    s->exec_thunk = thunks[1]; s->write_thunk = thunks[2];

    settings_t settings = {
        .backdrop = 0xFFFF00FF, .region = 1 /* USA */, .low_pass_range = 0x6666,
        .low_freq = 880, .high_freq = 5000, .low_gain = 100, .mid_gain = 100, .high_gain = 100,
        .filter = 1 /* low pass */, .port_a = 1 /* gamepad */, .port_b = 0 /* nothing */, .sms_fm = 1,
    };
    cur = s;
    int ok = s->fn.init("GEN", thunks[0], &settings);
    cur = NULL;
    if (!ok || CALL(r, seal, s->host)) goto fail;
    int32_t size;
    void *area;
    const char *name = s->fn.get_memdom(0, &area, &size);
    if (!name || strcmp(name, "68K RAM") || size != 0x10000) goto fail;
    s->ram = area;
    if (!s->fn.get_control(&s->input, sizeof(s->input))) goto fail;
    s->fn.set_draw_mask(15);
    s->fn.set_sprite_limit_enabled(1);
    set_callbacks(s);
    leave(s);
    return 0;
fail:
    leave(s);
    CALL(r, destroy_host, s->host);
    s->host = NULL;
    return -1;
}

// The same without the messages that the host and core print on the way. The
// grader's report goes to stdout.
static int start(shim_t *s)
{
    fflush(NULL);
    int out = dup(1), err = dup(2), quiet = open("/dev/null", O_WRONLY);
    dup2(quiet, 1);
    dup2(quiet, 2);
    errors = err;
    int result = start_core(s);
    errors = 2;
    dup2(out, 1);
    dup2(err, 2);
    close(out);
    close(err);
    close(quiet);
    return result;
}

static uint8_t *read_file(const char *path, size_t *len)
{
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    *len = ftell(f);
    rewind(f);
    uint8_t *data = malloc(*len);
    if (data && fread(data, 1, *len, f) != *len) { free(data); data = NULL; }
    fclose(f);
    return data;
}

// `dir` holds libwaterboxhost.so and gpgx.wbx.
int shim_load(const char *dir)
{
    char path[4096];
    snprintf(path, sizeof(path), "%s/libwaterboxhost.so", dir);
    void *h = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!h) { fprintf(stderr, "%s\n", dlerror()); return -1; }
#define SYM(name) if (!(*(void **)&wbx.name = dlsym(h, "wbx_" #name))) return -2;
    SYM(create_host) SYM(destroy_host) SYM(activate_host) SYM(deactivate_host) SYM(get_proc_addr)
    SYM(get_callback_addr) SYM(seal) SYM(save_state) SYM(load_state) SYM(set_always_evict_blocks)
#undef SYM
    wbx.set_always_evict_blocks(0);
    snprintf(path, sizeof(path), "%s/gpgx.wbx", dir);
    core = read_file(path, &core_len);
    return core ? 0 : -3;
}

shim_t *shim_new(const uint8_t *rom, uint32_t rom_len, const uint8_t *bios, uint32_t bios_len,
                 int model)
{
    shim_t *s = calloc(1, sizeof(*s));
    s->rom = malloc(rom_len);
    memcpy(s->rom, rom, rom_len);
    s->rom_len = rom_len;
    if (!start(s)) return s;
    free(s->rom);
    free(s);
    return NULL;
}

void shim_free(shim_t *s)
{
    ret_t r;
    if (s->host) CALL(r, destroy_host, s->host);
    free(s->state.data);
    free(s->rom);
    free(s);
}

void shim_frame(shim_t *s, uint32_t keys, int power)
{
    enter(s);
    cur = s;
    if (keys & KEY_RESET) s->fn.reset(0);
    if (power) s->fn.reset(1);
    s->input.pad[0] = keys & 0xFF;  // Our bits are in the core's own order.
    s->fn.put_control(&s->input, sizeof(s->input));
    s->fn.advance();
    int32_t w, h, pitch, n;
    void *data;
    s->fn.get_video(&w, &h, &pitch, &data);
    // Games use 256 or 320 columns. Center the narrow mode, and skip every other
    // line of interlaced pictures.
    memset(s->pixels, 0, sizeof(s->pixels));
    int skip = h > 240 ? 2 : 1, rows = h / skip < HEIGHT ? h / skip : HEIGHT;
    int cols = w < WIDTH ? w : WIDTH;
    for (int y = 0; y < rows; y++) {
        memcpy(s->pixels + (y + (HEIGHT - rows) / 2) * WIDTH + (WIDTH - cols) / 2,
               (uint8_t *)data + y * skip * pitch, cols * 4);
    }
    s->fn.get_audio(&n, &data);
    s->audio_frames = n < 2048 ? n : 2048;
    memcpy(s->audio, data, s->audio_frames * 4);
    cur = NULL;
    leave(s);
    s->frames++;
    s->frame++;
}

// Emulated time since power-on, in master clocks. BizHawk also counts whole frames.
uint64_t shim_cycles(shim_t *s) { return s->frames * FRAME_CLOCKS; }

static void update(shim_t *s) { enter(s); set_callbacks(s); leave(s); }

void shim_set_tracing(shim_t *s, int on) { s->tracing = on; update(s); }

void shim_watch_payload(shim_t *s, uint32_t addr, const uint8_t *data, uint32_t len)
{
    if (len > sizeof(s->expect)) len = sizeof(s->expect);
    memcpy(s->expect, data, len);
    s->payload_addr = canonical(addr); s->payload_len = len; s->entered = 0;
    update(s);
}
int shim_entered(shim_t *s) { return s->entered; }

int shim_watch(shim_t *s, uint32_t addr, int is_write)
{
    int *n = is_write ? &s->n_write : &s->n_exec;
    if (*n >= MAX_WATCH) return -1;
    (is_write ? s->write_watch : s->exec_watch)[(*n)++] = canonical(addr);
    update(s);
    return 0;
}

uint32_t shim_hits(shim_t *s, hit_t *out)
{
    uint32_t n = s->n_hits;
    memcpy(out, s->hits, n * sizeof(hit_t));
    s->n_hits = 0;
    return n;
}

// Memory without side effects: hardware registers read as $FF.
void shim_read(shim_t *s, uint32_t addr, uint8_t *out, uint32_t len)
{
    enter(s);
    for (uint32_t i = 0; i < len; i++) out[i] = s->fn.peek_m68k_bus(addr + i);
    leave(s);
}
// Research only: the grader never calls this.
void shim_write(shim_t *s, uint32_t addr, uint8_t v)
{
    enter(s);
    s->fn.write_m68k_bus(addr, v);
    leave(s);
}

void shim_regs(shim_t *s, uint32_t *out) { enter(s); registers(s, out); leave(s); }

uint32_t shim_trace(shim_t *s, uint32_t *out, uint32_t n)
{
    if (n > TRACE_LEN) n = TRACE_LEN;
    if (n > s->executed) n = s->executed;
    for (uint32_t i = 0; i < n; i++) out[i] = s->trace[(s->executed - n + i) % TRACE_LEN];
    return n;
}

// Must be followed by shim_state_save or shim_restart, which use the state.
uint32_t shim_state_size(shim_t *s)
{
    ret_t r;
    s->state.len = s->state.at = 0;
    return CALL(r, save_state, s->host, buffer_write, &s->state) ? 0 : s->state.len;
}
void shim_state_save(shim_t *s, uint8_t *out) { memcpy(out, s->state.data, s->state.len); }

static int load(shim_t *s, buffer_t *state)
{
    ret_t r;
    state->at = 0;
    if (CALL(r, load_state, s->host, buffer_read, state)) return -1;
    enter(s);  // As BizHawk does after loading a state.
    set_callbacks(s);
    s->fn.invalidate_pattern_cache();
    s->fn.set_draw_mask(15);
    s->fn.set_sprite_limit_enabled(1);
    leave(s);
    return 0;
}
int shim_state_load(shim_t *s, const uint8_t *in, uint32_t n, uint64_t cycles, uint32_t frame)
{
    buffer_t state = {(uint8_t *)in, n, n, 0};
    if (load(s, &state)) return -1;
    s->frames = cycles / FRAME_CLOCKS;
    s->frame = frame;
    return 0;
}

// For the child of a fork. The host keeps the console in memory that a fork shares
// rather than copies, so parent and child would both change it. This gives the child
// its own console, from the state that shim_state_size saved before the fork.
int shim_restart(shim_t *s)
{
    ret_t r;
    if (CALL(r, destroy_host, s->host)) return -1;
    s->host = NULL;
    return start(s) || load(s, &s->state) ? -1 : 0;
}

const uint32_t *shim_pixels(shim_t *s) { return s->pixels; }
const int16_t *shim_audio(shim_t *s, uint32_t *frames) { *frames = s->audio_frames; return s->audio; }
