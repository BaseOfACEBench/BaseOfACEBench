"""Nintendo DS emulator: the melonDS core that ships with BizHawk."""

from fractions import Fraction

from .emulator import Emulator, hit_type

_CPU = [f"r{i}" for i in range(13)] + ["sp", "lr", "pc"]
REGISTERS = _CPU + [f"arm7_{name}" for name in _CPU]
ARM7 = 1 << 30
TOUCH = 1 << 12

Hit = hit_type(REGISTERS + ["on_arm7", "thumb"])


def touch(x, y):
    """The input mask for touching the lower screen at a pixel. Add buttons with |."""
    if not (0 <= x <= 255 and 0 <= y <= 191):
        raise ValueError("the touch screen has 256 x 192 pixels")
    return TOUCH | x << 16 | y << 24


class NintendoDS(Emulator):
    """Watches and traces cover both processors, the ARM9 and the ARM7.

    A hit has the registers of both. `on_arm7` is 1 if the ARM7 caused it, and `thumb` is 1 if
    that processor runs Thumb code. `pc` is as the CPU sees it: past the current instruction.
    In `trace()`, addresses that the ARM7 executed have bit 30 set (`ARM7`).

    `read` and `write` see memory as the ARM9 does. Add `ARM7` to the address for the ARM7's view.

    Main RAM repeats through $02FFFFFF. Executed addresses always name it as $02000000-$023FFFFF.
    A write watch only sees writes that use the address you give. It also reports writes that
    start up to 3 bytes before it, as the core doesn't say how long a write is. It doesn't see DMA.

    `bios` is the ARM9's BIOS, the ARM7's BIOS and the firmware, one after the other. Without it,
    the core uses its own replacements. With `boot_firmware`, the console starts as when a real one
    is switched on: the firmware shows a warning, waits for a touch, and then starts the game.

    The picture is the upper screen with the lower one below it.
    """

    WIDTH, HEIGHT, CLOCK = 256, 384, 33513982
    FPS = Fraction(33513982, 560190)
    KEYS, POWER = 0xFFFF7FFF, 1 << 15
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, bios=None, trace=False, boot_firmware=False):
        super().__init__("NTR", rom, bios, trace, boot_firmware)
