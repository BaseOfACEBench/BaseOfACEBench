# Adding a console

Each console has one page here, which is also installed in its agent image at
`/etc/ace/docs/`. Write it for the agent: exact machine definition, submission
details, payload rules and tools.

| Part | Game Boy Advance example |
|---|---|
| Reference emulator wrapper | `kit/src/emulator/mgba.rs`. Shared parts are in `mod.rs` next to it |
| Its Python class, for agents | `kit/python/acekit/mgba.py` |
| Movie format, machine settings, whether it needs a BIOS | `CONSOLES` in `kit/src/bk2.rs` |
| Payload generator | `arm` and `expect_arm` in `kit/src/payloads.rs` |
| Everything above, tied together | `SYSTEMS` in `kit/src/systems.rs`, and for Python in `kit/python/acekit/systems.py` |
| Image module, and the console's name in the flake | `nix/systems/gba.nix`, `consoles` in `flake.nix` |
| Pilot task with a known solution | `tasks/gba/overrun`, `tasks` in `nix/packages.nix`, `facts` in `nix/checks.nix` |
| Its name in videos and in the agent's prompt | `kit/src/video.rs` |
| Buttons in videos, and a branding strip | `kit/src/render/overlay.rs`, `assets/branding/` |
| Second emulator (optional) | `second_emulator` in `kit/src/grade.rs` |

The cores that BizHawk has from Mednafen share `kit/src/emulator/nyma.rs`, and need a file there with little more than their
settings and buttons: see `ngpc.rs`. The PlayStation has its own copy of that code.

Some BizHawk cores, such as the Genesis one, run inside its Waterbox host. Three
things then differ, all handled in `genesis.rs`:

- A forked process shares the console's memory with its parent instead of getting a
  copy, and both crash or corrupt each other. The console has to be saved before
  each fork and rebuilt in the child.
- The host prints messages to stdout, where the grader's report goes.
- Callbacks into our code have to be registered with the host.

| Console | Status | Notes |
|---|---|---|
| [Game Boy and Game Boy Color](gameboy.md) | Pilot working | BizHawk's SameBoy core, checked against Gambatte |
| [Game Boy Advance](gba.md) | Pilot working | BizHawk's mGBA core. No second emulator yet |
| [Genesis and Sega CD](genesis.md) | Pilot working | BizHawk's Genesis Plus GX core. For the Sega CD, it is built from its source with a small patch that tells the two processors apart, and only the first counts. PicoDrive, its other Genesis core, can't report what the CPU executes. No second emulator yet |
| [Master System and Game Gear](sms.md) | Pilot working | BizHawk's Genesis Plus GX core, built from its source with a small patch that reports what the Z80 does. The Genesis still uses BizHawk's own build. BizHawk's default core for these, SMSHawk, is written in C#, so our library can't load it. No second emulator yet |
| [SNES](snes.md) | Pilot working | BizHawk's bsnes core, built from its source with a small patch that reports what the SA-1 does. Checked against Mesen-S. Other cartridge processors run, but can't be watched |
| [Nintendo 64](n64.md) | Pilot working | BizHawk's Ares64 core, built from its source with a small patch that reports what the CPU does. It interprets the CPU's code, because the version that recompiles it doesn't emulate what the caches hold. BizHawk's default core, Mupen64Plus, isn't in its Linux release. No 64DD, and no second emulator yet |
| [Nintendo DS](nds.md) | Pilot working | BizHawk's melonDS core, which also runs in Waterbox. Its hooks don't say which processor they are about, so `melonds.rs` works it out from the program counters. No DSi, and no second emulator yet, except [to check the caches](../grading.md#the-caches-of-the-ds) |
| [NES](nes.md) | Pilot working | BizHawk's QuickerNES core, checked against Mesen. BizHawk's more exact NES core, NesHawk, is written in C#, so our library can't load it |
| [PC Engine, TurboGrafx-16 and SuperGrafx](pce.md) | Pilot working | BizHawk's TurboNyma core (Mednafen), its default for these, built from its source with a small patch that reports what the CPU does. HuCards, and games on CD. No second emulator yet: libretro's, Beetle, is also based on Mednafen, and BizHawk's older core, PCEHawk, is written in C#, so our library can't load it |
| [PlayStation](psx.md) | Pilot working | BizHawk's Nymashock core (Mednafen), built from its source with a small patch that reports what the CPU does. Games with CD audio or several discs work, from every region. No second emulator: see [why](psx.md#for-task-authors) |
| [Neo Geo Pocket Color](ngpc.md) | Pilot working | BizHawk's NeoPop core (Mednafen), built from its source with a small patch that reports what the CPU does. It has a replacement for the BIOS built in, and can't use a real one. No second emulator yet |
| [Saturn](saturn.md) | Pilot working | BizHawk's Saturnus core (Mednafen), built from its source with a small patch that reports what the two main processors do. It doesn't emulate that their caches can hold old code. No second emulator yet |
| [WonderSwan and WonderSwan Color](wonderswan.md) | Pilot working | BizHawk's Cygne core, based on Mednafen's. It needs no BIOS, and can't use one. No second emulator yet: libretro's, Beetle, is also based on Mednafen's |
