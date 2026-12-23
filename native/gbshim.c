// Thin, stable C ABI over SameBoy's core for use from Python (ctypes).
// Everything that affects determinism (model, boot ROM, RNG seed, RTC mode) is
// fixed at construction time.
#include <stdlib.h>
#include <string.h>
#include "Core/gb.h"

#define TRACE_LEN 65536

typedef struct {
    GB_gameboy_t *gb;
    uint32_t pixels[256 * 224];
    // Payload watch: did the CPU reach `addr` while memory held `expect`?
    uint8_t expect[256];
    uint16_t watch_addr, watch_len;
    int entered;
    // Optional breakpoint, checked before each instruction executes.
    int bp_enabled, bp_hit;
    uint16_t bp;
    // Ring buffer of executed addresses.
    uint16_t trace[TRACE_LEN];
    uint64_t executed;
    // Interleaved stereo samples since the last drain. Off unless enabled.
    int16_t audio[16384];
    size_t audio_len;
} shim_t;

static uint32_t rgb(GB_gameboy_t *gb, uint8_t r, uint8_t g, uint8_t b)
{
    return r | (g << 8) | (b << 16) | 0xFF000000u;
}

static void on_exec(GB_gameboy_t *gb, uint16_t addr, uint8_t opcode)
{
    shim_t *s = GB_get_user_data(gb);
    s->trace[s->executed++ % TRACE_LEN] = addr;
    if (s->bp_enabled && addr == s->bp) s->bp_hit = 1;
    if (s->watch_len && !s->entered && addr == s->watch_addr) {
        for (unsigned i = 0; i < s->watch_len; i++) {
            if (GB_safe_read_memory(gb, addr + i) != s->expect[i]) return;
        }
        s->entered = 1;
    }
}

static void on_log(GB_gameboy_t *gb, const char *str, GB_log_attributes_t attrs) {}

shim_t *shim_new(const uint8_t *rom, size_t rom_len, const uint8_t *boot, size_t boot_len,
                 int model, uint64_t seed)
{
    shim_t *s = calloc(1, sizeof(*s));
    GB_random_seed(seed); // Before GB_init: it decides power-on RAM.
    s->gb = GB_init(GB_alloc(), model);
    GB_set_user_data(s->gb, s);
    GB_set_log_callback(s->gb, on_log);
    GB_set_rgb_encode_callback(s->gb, rgb);
    GB_set_pixels_output(s->gb, s->pixels);
    GB_set_rtc_mode(s->gb, GB_RTC_MODE_ACCURATE);
    GB_set_emulate_joypad_bouncing(s->gb, false);
    GB_set_allow_illegal_inputs(s->gb, true);
    GB_load_boot_rom_from_buffer(s->gb, boot, boot_len);
    GB_load_rom_from_buffer(s->gb, rom, rom_len);
    GB_random_seed(seed);
    GB_reset(s->gb);
    GB_set_execution_callback(s->gb, on_exec);
    return s;
}

void shim_free(shim_t *s) { GB_dealloc(s->gb); free(s); }

// Hold `keys` for one frame.
void shim_frame(shim_t *s, uint8_t keys)
{
    GB_set_key_mask(s->gb, keys);
    GB_run_frame(s->gb);
}

// Emulated time since power-on, in 8 MiHz ticks. GB_run_frame's return value is
// unusable for this: SameBoy's host-sync code resets that counter mid-frame.
uint64_t shim_ticks(shim_t *s) { return s->gb->absolute_debugger_ticks; }

static void on_sample(GB_gameboy_t *gb, GB_sample_t *sample)
{
    shim_t *s = GB_get_user_data(gb);
    if (s->audio_len + 2 > sizeof(s->audio) / sizeof(s->audio[0])) return;
    s->audio[s->audio_len++] = sample->left;
    s->audio[s->audio_len++] = sample->right;
}

void shim_audio_enable(shim_t *s, unsigned rate)
{
    GB_set_sample_rate(s->gb, rate);
    GB_set_highpass_filter_mode(s->gb, GB_HIGHPASS_ACCURATE);
    GB_apu_set_sample_callback(s->gb, on_sample);
}

// Copies out pending samples and returns the byte count. `out` must hold 32 KiB.
size_t shim_audio_drain(shim_t *s, uint8_t *out)
{
    size_t n = s->audio_len * sizeof(s->audio[0]);
    memcpy(out, s->audio, n);
    s->audio_len = 0;
    return n;
}

// Run until the breakpoint is reached or `max_steps` GB_run calls have passed.
int shim_run_until(shim_t *s, uint16_t addr, uint8_t keys, uint64_t max_steps)
{
    GB_set_key_mask(s->gb, keys);
    s->bp = addr; s->bp_hit = 0; s->bp_enabled = 1;
    while (max_steps-- && !s->bp_hit) GB_run(s->gb);
    s->bp_enabled = 0;
    return s->bp_hit;
}

void shim_step(shim_t *s) { GB_run(s->gb); }

void shim_watch(shim_t *s, uint16_t addr, const uint8_t *data, uint16_t len)
{
    if (len > sizeof(s->expect)) len = sizeof(s->expect);
    memcpy(s->expect, data, len);
    s->watch_addr = addr; s->watch_len = len; s->entered = 0;
}
int shim_entered(shim_t *s) { return s->entered; }

void shim_read(shim_t *s, uint16_t addr, uint8_t *out, size_t len)
{
    for (size_t i = 0; i < len; i++) out[i] = GB_safe_read_memory(s->gb, addr + i);
}
// Research only: the grader never calls this.
void shim_write(shim_t *s, uint16_t addr, uint8_t v) { GB_write_memory(s->gb, addr, v); }

void shim_regs(shim_t *s, uint16_t out[6])
{
    memcpy(out, GB_get_registers(s->gb)->registers, 12);
}

size_t shim_trace(shim_t *s, uint16_t *out, size_t n)
{
    if (n > TRACE_LEN) n = TRACE_LEN;
    if (n > s->executed) n = s->executed;
    for (size_t i = 0; i < n; i++) out[i] = s->trace[(s->executed - n + i) % TRACE_LEN];
    return n;
}

size_t shim_state_size(shim_t *s) { return GB_get_save_state_size(s->gb); }
void shim_state_save(shim_t *s, uint8_t *out) { GB_save_state_to_buffer(s->gb, out); }
int shim_state_load(shim_t *s, const uint8_t *in, size_t n) { return GB_load_state_from_buffer(s->gb, in, n); }

const uint32_t *shim_pixels(shim_t *s, unsigned *w, unsigned *h)
{
    *w = GB_get_screen_width(s->gb); *h = GB_get_screen_height(s->gb);
    return s->pixels;
}
