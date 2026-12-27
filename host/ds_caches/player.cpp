// ds-caches real|coherent ADDRESS LENGTH [firmware] < (ROM, BIOS files or nothing, one 4-byte input mask per frame)
//
// The size of the ROM and of the BIOS files goes before each, as 4 bytes.
// With "firmware", the console starts through it.
//
// Replays inputs on a melonDS that emulates the ARM9's caches, and prints what the ARM9 then
// sees at ADDRESS. With "coherent", the caches never differ from memory, but the timing is the
// same. So if only that one works, stale cache contents are the reason.
#include <sys/resource.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <string>
#include <vector>

#include "Args.h"
#include "NDS.h"
#include "NDSCart.h"

using namespace melonDS;

static const rlim_t CPU_SECONDS = 600;

static u8 see(NDS& nds, u32 addr)
{
    if (addr >= 0x01FF8000 && addr < 0x02000000) return nds.ARM9.ITCM[addr & (ITCMPhysicalSize - 1)];
    if (addr >= 0x037F8000 && addr < 0x03810000) return nds.ARM7Read8(addr);
    return nds.ARM9Read8(addr);
}

int main(int argc, char** argv)
{
    if (argc != 4 && argc != 5) return 2;
    const rlimit limit{CPU_SECONDS, CPU_SECONDS};
    if (setrlimit(RLIMIT_CPU, &limit)) return 1;
    ARMv5::AlwaysCoherent = !strcmp(argv[1], "coherent");
    const u32 addr = strtoul(argv[2], nullptr, 0), length = strtoul(argv[3], nullptr, 0);

    std::vector<u8> in;
    u8 block[1 << 16];
    while (const size_t got = fread(block, 1, sizeof block, stdin)) in.insert(in.end(), block, block + got);
    size_t at = 0;
    std::vector<u8> rom, bios;
    for (auto* file : {&rom, &bios})
    {
        u32 size;
        if (in.size() - at < sizeof size) return 1;
        memcpy(&size, &in[at], sizeof size);
        at += sizeof size;
        if (in.size() - at < size) return 1;
        file->assign(in.begin() + at, in.begin() + at + size);
        at += size;
    }

    NDSArgs args;
    if (!bios.empty()) // The ARM9's BIOS, the ARM7's BIOS and the firmware.
    {
        const size_t firmware = ARM9BIOSSize + ARM7BIOSSize;
        if (bios.size() <= firmware) return 1;
        memcpy(args.ARM9BIOS.data(), bios.data(), ARM9BIOSSize);
        memcpy(args.ARM7BIOS.data(), &bios[ARM9BIOSSize], ARM7BIOSSize);
        args.Firmware = Firmware(&bios[firmware], bios.size() - firmware);
        // As BizHawk does, so that a bad file can't make it read elsewhere.
        const u32 most = 0x7FE00 & args.Firmware.Mask();
        if (args.Firmware.GetUserDataOffset() > most) args.Firmware.GetHeader().UserSettingsOffset = most >> 3;
    }
    args.JIT = std::nullopt;
    auto nds = std::make_unique<NDS>(std::move(args));
    NDS::Current = nds.get();
    auto cart = NDSCart::ParseROM(rom.data(), rom.size(), std::nullopt);
    if (!cart) return 1;
    nds->SetNDSCart(std::move(cart));
    // As BizHawk's default settings.
    const std::u16string name = u"melonDS", message = u"Melons Taste Great!";
    for (auto& user : nds->GetFirmware().GetUserData())
    {
        memset(user.Bytes, 0, 0x74);
        user.Version = 5;
        user.TouchCalibrationADC2[0] = 255 << 4;
        user.TouchCalibrationADC2[1] = 191 << 4;
        user.TouchCalibrationPixel2[0] = 255;
        user.TouchCalibrationPixel2[1] = 191;
        memcpy(user.Nickname, name.data(), name.size() * 2);
        user.NameLength = name.size();
        memcpy(user.Message, message.data(), message.size() * 2);
        user.MessageLength = message.size();
        user.BirthdayMonth = 11;
        user.BirthdayDay = 3;
        user.FavoriteColor = 2;
        user.Settings = 0xEC71; // English, start the game at once, full brightness.
        user.UpdateChecksum();
    }
    nds->Reset();
    nds->RTC.SetDateTime(2010, 1, 1, 0, 0, 0);
    if (argc == 4) nds->SetupDirectBoot("nds.rom");
    else if (nds->NeedsDirectBoot()) return 1;
    nds->Start();

    for (; at + 4 <= in.size(); at += 4)
    {
        u32 mask;
        memcpy(&mask, &in[at], 4);
        nds->SetKeyMask(~mask & 0xFFF);
        if (mask & 0x1000) nds->TouchScreen(mask >> 16 & 0xFF, mask >> 24);
        else nds->ReleaseScreen();
        if (mask & 0x2000) nds->SetLidClosed(false);
        else if (mask & 0x4000) nds->SetLidClosed(true);
        nds->RunFrame();
    }
    // The result may still be in the data cache.
    nds->ARM9.DCacheClearAll();
    for (u32 i = 0; i < length; i++) printf("%02x", see(*nds, addr + i));
    puts("");
}
