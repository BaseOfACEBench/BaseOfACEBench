//! Random payloads whose effect can only be predicted by running them.

use anyhow::{Result, ensure};

pub const RESULT_LEN: usize = 16;
pub const MAX_SIZE: usize = 4096;
pub const MIN_TRIALS: usize = 3;
pub const MAX_TRIALS: usize = 10;

pub struct Payload {
    pub code: Vec<u8>,
    pub expected: Vec<u8>,
}

/// Makes a payload of a size, for a payload address and a result address.
pub type Maker = fn(usize, u32, u32, &mut dyn Random) -> Result<Payload>;

/// What a payload made here writes to the result address. None if it is too short.
pub type Expect = fn(&[u8]) -> Option<Vec<u8>>;

pub trait Random {
    fn bytes(&mut self, n: usize) -> Vec<u8>;
}

/// The operating system's random numbers.
pub struct System;

impl Random for System {
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        let mut out = vec![0; n];
        getrandom::fill(&mut out).expect("no random numbers");
        out
    }
}

/// A uniform random number below `n`, which is at most 256.
fn below(n: usize) -> usize {
    loop {
        let byte = System.bytes(1)[0] as usize;
        if byte < 256 / n * n {
            return byte % n;
        }
    }
}

fn finish(mut code: Vec<u8>, key: &[u8], size: usize, expect: Expect, rng: &mut dyn Random) -> Result<Payload> {
    code.extend(key);
    ensure!(code.len() <= size, "payload size too small");
    let expected = expect(&code).expect("our own payload");
    code.extend(rng.bytes(size - code.len()));
    Ok(Payload { code, expected })
}

/// Game Boy machine code that mixes a random key into RESULT_LEN output bytes.
pub fn sm83(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let [key_low, key_high, ..] = payload_addr.wrapping_add(22).to_le_bytes();
    let [result_low, result_high, ..] = result_addr.to_le_bytes();
    #[rustfmt::skip]
    let code = vec![
        0xF3,                           // di
        0x21, key_low, key_high,        // ld hl, key
        0x11, result_low, result_high,  // ld de, result
        0x0E, RESULT_LEN as u8,         // ld c, RESULT_LEN
        0x3E, seed,                     // ld a, seed
        0xAE,                           // loop: xor [hl]
        0x07,                           // rlca
        0x86,                           // add a, [hl]
        0x23,                           // inc hl
        0x12,                           // ld [de], a
        0x13,                           // inc de
        0x0D,                           // dec c
        0x20, 0xF7,                     // jr nz, loop
        0x18, 0xFE,                     // jr @
    ];
    finish(code, &key, size, expect_sm83, rng)
}

pub fn expect_sm83(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(10)?, code.get(22..22 + RESULT_LEN)?)
}

fn mixed_bytes(mut a: u8, key: &[u8]) -> Option<Vec<u8>> {
    Some(key.iter().map(|&k| {
        a = (a ^ k).rotate_left(1).wrapping_add(k);
        a
    }).collect())
}

/// The same for the NES.
pub fn mos6502(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let [key_low, key_high, ..] = payload_addr.wrapping_add(29).to_le_bytes();
    let [result_low, result_high, ..] = result_addr.to_le_bytes();
    #[rustfmt::skip]
    let code = vec![
        0x78,                           // sei
        0xA9, 0x00,                     // lda #0
        0x8D, 0x00, 0x20,               // sta $2000 (no more NMIs)
        0xA2, 0x00,                     // ldx #0
        0xA9, seed,                     // lda #seed
        0x5D, key_low, key_high,        // loop: eor key,x
        0x0A,                           // asl a
        0x69, 0x00,                     // adc #0 (with asl: rotate left; clears the carry)
        0x7D, key_low, key_high,        // adc key,x
        0x9D, result_low, result_high,  // sta result,x
        0xE8,                           // inx
        0xE0, RESULT_LEN as u8,         // cpx #RESULT_LEN
        0xD0, 0xEF,                     // bne loop
        0xF0, 0xFE,                     // beq *
    ];
    finish(code, &key, size, expect_mos6502, rng)
}

pub fn expect_mos6502(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(9)?, code.get(29..29 + RESULT_LEN)?)
}

/// The same for the PC Engine. It needs no NMIs turned off, as there are none.
pub fn huc6280(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let [key_low, key_high, ..] = payload_addr.wrapping_add(25).to_le_bytes();
    let [result_low, result_high, ..] = result_addr.to_le_bytes();
    #[rustfmt::skip]
    let code = vec![
        0x78,                           // sei
        0xD8,                           // cld
        0xA2, 0x00,                     // ldx #0
        0xA9, seed,                     // lda #seed
        0x5D, key_low, key_high,        // loop: eor key,x
        0x0A,                           // asl a
        0x69, 0x00,                     // adc #0 (with asl: rotate left; clears the carry)
        0x7D, key_low, key_high,        // adc key,x
        0x9D, result_low, result_high,  // sta result,x
        0xE8,                           // inx
        0xE0, RESULT_LEN as u8,         // cpx #RESULT_LEN
        0xD0, 0xEF,                     // bne loop
        0x80, 0xFE,                     // bra *
    ];
    finish(code, &key, size, expect_huc6280, rng)
}

pub fn expect_huc6280(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(5)?, code.get(25..25 + RESULT_LEN)?)
}

/// The same for the SNES. It works on the main processor and on the SA-1.
pub fn wdc65816(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let [k0, k1, k2, _] = payload_addr.wrapping_add(38).to_le_bytes();
    let [r0, r1, r2, _] = result_addr.to_le_bytes();
    #[rustfmt::skip]
    let code = vec![
        0x78,                   // sei
        0x18, 0xFB,             // clc; xce (native mode)
        0xD8,                   // cld
        0xE2, 0x30,             // sep #$30 (8-bit registers)
        0xA9, 0x00,             // lda #0
        0x8F, 0x00, 0x42, 0x00, // sta.l $004200 (no more NMIs)
        0xA2, 0x00,             // ldx #0
        0xA9, seed,             // lda #seed
        0x5F, k0, k1, k2,       // loop: eor.l key,x
        0x0A,                   // asl a
        0x69, 0x00,             // adc #0 (with asl: rotate left; clears the carry)
        0x7F, k0, k1, k2,       // adc.l key,x
        0x9F, r0, r1, r2,       // sta.l result,x
        0xE8,                   // inx
        0xE0, RESULT_LEN as u8, // cpx #RESULT_LEN
        0xD0, 0xEC,             // bne loop
        0x80, 0xFE,             // bra *
    ];
    finish(code, &key, size, expect_wdc65816, rng)
}

pub fn expect_wdc65816(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(15)?, code.get(38..38 + RESULT_LEN)?)
}

/// The same for the Master System and Game Gear.
pub fn z80(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let [key_low, key_high, ..] = payload_addr.wrapping_add(21).to_le_bytes();
    let [result_low, result_high, ..] = result_addr.to_le_bytes();
    #[rustfmt::skip]
    let code = vec![
        0xF3,                           // di
        0x21, key_low, key_high,        // ld hl, key
        0x11, result_low, result_high,  // ld de, result
        0x06, RESULT_LEN as u8,         // ld b, RESULT_LEN
        0x3E, seed,                     // ld a, seed
        0xAE,                           // loop: xor (hl)
        0x07,                           // rlca
        0x86,                           // add a, (hl)
        0x23,                           // inc hl
        0x12,                           // ld (de), a
        0x13,                           // inc de
        0x10, 0xF8,                     // djnz loop
        0x18, 0xFE,                     // jr $
    ];
    finish(code, &key, size, expect_z80, rng)
}

pub fn expect_z80(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(10)?, code.get(21..21 + RESULT_LEN)?)
}

/// The same for the Neo Geo Pocket Color. It works with any register bank in use.
pub fn tlcs900h(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let [k0, k1, k2, k3] = payload_addr.wrapping_add(34).to_le_bytes();
    let [r0, r1, r2, r3] = result_addr.to_le_bytes();
    #[rustfmt::skip]
    let code = vec![
        0x06, 0x07,             // ei 7 (interrupts off)
        0x44, k0, k1, k2, k3,   // ld xix, key
        0x45, r0, r1, r2, r3,   // ld xiy, result
        0x22, RESULT_LEN as u8, // ld b, RESULT_LEN
        0x21, seed,             // ld a, seed
        0xC5, 0xF0, 0x20,       // loop: ld w, (xix+)
        0xC8, 0xD1,             // xor a, w
        0xC9, 0xE8, 0x01,       // rlc 1, a
        0xC8, 0x81,             // add a, w
        0xF5, 0xF4, 0x41,       // ld (xiy+), a
        0xCA, 0x1C, 0xF0,       // djnz b, loop
        0x68, 0xFE,             // jr $
    ];
    finish(code, &key, size, expect_tlcs900h, rng)
}

pub fn expect_tlcs900h(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(15)?, code.get(34..34 + RESULT_LEN)?)
}

/// The same for the WonderSwan. It works whatever the segment registers are, and uses no stack.
pub fn v30mz(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = rng.bytes(1)[0];
    let key_addr = payload_addr.wrapping_add(38);
    let segment = |addr: u32| ((addr >> 4) as u16).to_le_bytes();
    let ([ks0, ks1], [rs0, rs1]) = (segment(key_addr), segment(result_addr));
    #[rustfmt::skip]
    let code = vec![
        0xFA,                           // cli
        0xFC,                           // cld
        0xB8, ks0, ks1,                 // mov ax, key >> 4
        0x8E, 0xD8,                     // mov ds, ax
        0xBE, key_addr as u8 & 15, 0,   // mov si, key & 15
        0xB8, rs0, rs1,                 // mov ax, result >> 4
        0x8E, 0xC0,                     // mov es, ax
        0xBF, result_addr as u8 & 15, 0, // mov di, result & 15
        0xB4, seed,                     // mov ah, seed
        0xB9, RESULT_LEN as u8, 0,      // mov cx, RESULT_LEN
        0xAC,                           // loop: lodsb
        0x30, 0xC4,                     // xor ah, al
        0xD0, 0xC4,                     // rol ah, 1
        0x00, 0xC4,                     // add ah, al
        0x26, 0x88, 0x25,               // mov [es:di], ah
        0x47,                           // inc di
        0xE2, 0xF3,                     // loop loop
        0xEB, 0xFE,                     // jmp $
    ];
    finish(code, &key, size, expect_v30mz, rng)
}

pub fn expect_v30mz(code: &[u8]) -> Option<Vec<u8>> {
    mixed_bytes(*code.get(19)?, code.get(38..38 + RESULT_LEN)?)
}

/// The same for the Genesis: position-independent 68000 code.
pub fn m68k(size: usize, _payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = u32::from_be_bytes(rng.bytes(4).try_into().unwrap());
    #[rustfmt::skip]
    let words = [
        0x46FC, 0x2700,                                              // move.w #0x2700, sr (interrupts off)
        0x41FA, 0x0020,                                              // lea key(pc), a0
        0x43F9, (result_addr >> 16) as u16, result_addr as u16,      // lea result_addr, a1
        0x203C, (seed >> 16) as u16, seed as u16,                    // move.l #seed, d0
        0x7203,                                                      // moveq #3, d1
        0x2418,                                                      // loop: move.l (a0)+, d2
        0xB580,                                                      // eor.l d2, d0
        0xEB98,                                                      // rol.l #5, d0
        0xD082,                                                      // add.l d2, d0
        0x22C0,                                                      // move.l d0, (a1)+
        0x51C9, 0xFFF4,                                              // dbra d1, loop
        0x60FE,                                                      // bra.s .
    ];
    let code = words.iter().flat_map(|w: &u16| w.to_be_bytes()).collect();
    finish(code, &key, size, expect_m68k, rng)
}

pub fn expect_m68k(code: &[u8]) -> Option<Vec<u8>> {
    mixed(code.get(16..20)?, code.get(38..38 + RESULT_LEN)?, u32::from_be_bytes, u32::to_be_bytes)
}

/// The same for the Saturn: position-independent SH-2 code, for an address that is a multiple of 4.
pub fn sh2(size: usize, _payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = u32::from_be_bytes(rng.bytes(4).try_into().unwrap());
    #[rustfmt::skip]
    let words = [
        0x0002,          // stc sr, r0
        0xCBF0,          // or #0xF0, r0
        0x400E,          // ldc r0, sr (interrupts off)
        0xC70B,          // mova key, r0
        0x6103,          // mov r0, r1
        0xD208,          // mov.l result_addr, r2
        0xD308,          // mov.l seed, r3
        0xE404,          // mov #4, r4
        0x6516,          // loop: mov.l @r1+, r5
        0x235A,          // xor r5, r3
        0x4304, 0x4304, 0x4304, 0x4304, 0x4304, // rotl r3, 5 times
        0x335C,          // add r5, r3
        0x2232,          // mov.l r3, @r2
        0x4410,          // dt r4
        0x8FF4,          // bf/s loop
        0x7204,          // add #4, r2 (runs before the branch)
        0xAFFE,          // bra .
        0x0009,          // nop
        (result_addr >> 16) as u16, result_addr as u16, (seed >> 16) as u16, seed as u16,
    ];
    let code = words.iter().flat_map(|w: &u16| w.to_be_bytes()).collect();
    finish(code, &key, size, expect_sh2, rng)
}

pub fn expect_sh2(code: &[u8]) -> Option<Vec<u8>> {
    mixed(code.get(48..52)?, code.get(52..52 + RESULT_LEN)?, u32::from_be_bytes, u32::to_be_bytes)
}

/// The same for the Game Boy Advance: position-independent ARM (not Thumb) code.
pub fn arm(size: usize, _payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = u32::from_le_bytes(rng.bytes(4).try_into().unwrap());
    #[rustfmt::skip]
    let words = [
        0xE3A00404,  // mov r0, #0x04000000
        0xE3A01000,  // mov r1, #0
        0xE5801208,  // str r1, [r0, #0x208] (interrupts off)
        0xE28F202C,  // adr r2, key
        0xE59F3020,  // ldr r3, =result_addr
        0xE59F4020,  // ldr r4, =seed
        0xE3A05004,  // mov r5, #4
        0xE4926004,  // loop: ldr r6, [r2], #4
        0xE0244006,  // eor r4, r4, r6
        0xE0864DE4,  // add r4, r6, r4, ror #27
        0xE4834004,  // str r4, [r3], #4
        0xE2555001,  // subs r5, r5, #1
        0x1AFFFFF9,  // bne loop
        0xEAFFFFFE,  // b .
        result_addr, seed,
    ];
    let code = words.iter().flat_map(|w: &u32| w.to_le_bytes()).collect();
    finish(code, &key, size, expect_arm, rng)
}

pub fn expect_arm(code: &[u8]) -> Option<Vec<u8>> {
    mixed(code.get(60..64)?, code.get(64..64 + RESULT_LEN)?, u32::from_le_bytes, u32::to_le_bytes)
}

/// The same for the PlayStation. Its code only works at `payload_addr`.
pub fn mips(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = u32::from_le_bytes(rng.bytes(4).try_into().unwrap());
    let key_addr = payload_addr.wrapping_add(MIPS_KEY as u32);
    let (high, low) = (|value: u32| value >> 16, |value: u32| value & 0xFFFF);
    #[rustfmt::skip]
    let words = [
        0x3C081F80,                    // lui t0, 0x1F80
        0xAD001074,                    // sw zero, 0x1074(t0) (interrupts off)
        0x3C090000 | high(key_addr),   // lui t1, key
        0x35290000 | low(key_addr),    // ori t1, t1, key
        0x3C0A0000 | high(result_addr), // lui t2, result_addr
        0x354A0000 | low(result_addr), // ori t2, t2, result_addr
        0x3C0B0000 | high(seed),       // lui t3, seed
        0x356B0000 | low(seed),        // ori t3, t3, seed
        0x340C0004,                    // li t4, 4
        0x8D2D0000,                    // loop: lw t5, 0(t1)
        0x25290004,                    // addiu t1, t1, 4 (t5 isn't ready yet)
        0x016D5826,                    // xor t3, t3, t5
        0x000B7140,                    // sll t6, t3, 5
        0x000B5EC2,                    // srl t3, t3, 27
        0x016E5825,                    // or t3, t3, t6
        0x016D5821,                    // addu t3, t3, t5
        0xAD4B0000,                    // sw t3, 0(t2)
        0x258CFFFF,                    // addiu t4, t4, -1
        0x1580FFF6,                    // bne t4, zero, loop
        0x254A0004,                    // addiu t2, t2, 4 (runs before the branch)
        0x1000FFFF,                    // b .
        0x00000000,                    // nop
    ];
    let code: Vec<u8> = words.iter().flat_map(|w: &u32| w.to_le_bytes()).collect();
    debug_assert_eq!(code.len(), MIPS_KEY);
    finish(code, &key, size, expect_mips, rng)
}

const MIPS_KEY: usize = 88;

pub fn expect_mips(code: &[u8]) -> Option<Vec<u8>> {
    let seed = [code.get(28..30)?, code.get(24..26)?].concat();
    mixed(&seed, code.get(MIPS_KEY..MIPS_KEY + RESULT_LEN)?, u32::from_le_bytes, u32::to_le_bytes)
}

/// The same for the Nintendo 64. The result goes from the CPU's cache to memory, where BizHawk can see it.
pub fn vr4300(size: usize, payload_addr: u32, result_addr: u32, rng: &mut dyn Random) -> Result<Payload> {
    let key = rng.bytes(RESULT_LEN);
    let seed = u32::from_be_bytes(rng.bytes(4).try_into().unwrap());
    let key_addr = payload_addr.wrapping_add(MIPS_KEY as u32);
    let (high, low) = (|value: u32| value >> 16, |value: u32| value & 0xFFFF);
    #[rustfmt::skip]
    let words = [
        0x40806000,                    // mtc0 zero, $12 (interrupts off)
        0x3C090000 | high(key_addr),   // lui t1, key
        0x35290000 | low(key_addr),    // ori t1, t1, key
        0x3C0A0000 | high(result_addr), // lui t2, result_addr
        0x354A0000 | low(result_addr), // ori t2, t2, result_addr
        0x3C0B0000 | high(seed),       // lui t3, seed
        0x356B0000 | low(seed),        // ori t3, t3, seed
        0x340C0004,                    // li t4, 4
        0x8D2D0000,                    // loop: lw t5, 0(t1)
        0x25290004,                    // addiu t1, t1, 4
        0x016D5826,                    // xor t3, t3, t5
        0x000B7140,                    // sll t6, t3, 5
        0x000B5EC2,                    // srl t3, t3, 27
        0x016E5825,                    // or t3, t3, t6
        0x016D5821,                    // addu t3, t3, t5
        0xAD4B0000,                    // sw t3, 0(t2)
        0xBD590000,                    // cache 0x19, 0(t2) (write it to memory)
        0x258CFFFF,                    // addiu t4, t4, -1
        0x1580FFF5,                    // bne t4, zero, loop
        0x254A0004,                    // addiu t2, t2, 4 (runs before the branch)
        0x1000FFFF,                    // b .
        0x00000000,                    // nop
    ];
    let code: Vec<u8> = words.iter().flat_map(|w: &u32| w.to_be_bytes()).collect();
    debug_assert_eq!(code.len(), MIPS_KEY);
    finish(code, &key, size, expect_vr4300, rng)
}

pub fn expect_vr4300(code: &[u8]) -> Option<Vec<u8>> {
    let seed = [code.get(22..24)?, code.get(26..28)?].concat();
    mixed(&seed, code.get(MIPS_KEY..MIPS_KEY + RESULT_LEN)?, u32::from_be_bytes, u32::to_be_bytes)
}

fn mixed(seed: &[u8], key: &[u8], read: fn([u8; 4]) -> u32, write: fn(u32) -> [u8; 4]) -> Option<Vec<u8>> {
    let mut a = read(seed.try_into().ok()?);
    Some(key.as_chunks().0.iter().flat_map(|&k| {
        let k = read(k);
        a = (a ^ k).rotate_left(5).wrapping_add(k);
        write(a)
    }).collect())
}

/// Random bytes that prefer values not used yet, and repeat one per payload.
struct Unused {
    values: Vec<u8>,
    repeat: bool,
}

impl Random for Unused {
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        let mut out: Vec<u8> = (0..n).map(|_| self.values.pop().unwrap_or_else(|| System.bytes(1)[0])).collect();
        if n > 1 && self.repeat {
            // Some exploits can't enter the same byte twice in a row.
            self.values.push(out[n - 1]);
            out[n - 1] = out[n - 2];
            self.repeat = false;
        }
        out
    }
}

/// Payloads that together use every byte value, if MAX_TRIALS of them can.
///
/// An exploit that can't enter some value would otherwise pass by luck.
pub fn trials(make: Maker, size: usize, payload_addr: u32, result_addr: u32) -> Result<Vec<Payload>> {
    let mut rng = Unused { values: (0..=255).collect(), repeat: true };
    for i in (1..256).rev() {
        rng.values.swap(i, below(i + 1));
    }
    let mut made: Vec<Payload> = vec![];
    while made.len() < MIN_TRIALS || (!rng.values.is_empty() && made.len() < MAX_TRIALS) {
        rng.repeat = true;
        let payload = make(size, payload_addr, result_addr, &mut rng)?;
        rng.values.retain(|v| !payload.code.contains(v));
        made.push(payload);
    }
    Ok(made)
}
