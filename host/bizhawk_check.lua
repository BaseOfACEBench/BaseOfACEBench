-- Plays the loaded movie to its end, runs a few more frames, then dumps memory.
local out = assert(io.open(os.getenv("ACE_OUT"), "w"))
local addr = tonumber(os.getenv("ACE_ADDR"))

-- BizHawk pauses when a movie ends. While paused, emu.frameadvance() would never
-- return, but emu.yield() does.
local progress = assert(io.open(os.getenv("ACE_PROGRESS"), "w"))
local reported = 0
local function step()
	-- For ace-run-unless-stalled.
	if emu.framecount() >= reported + 10 then
		reported = emu.framecount()
		progress:write(".")
		progress:flush()
	end
	if client.ispaused() then client.unpause() end
	emu.yield()
end

-- What each core calls the memory its main CPU sees.
local domain = "System Bus"
for _, name in pairs(memory.getmemorydomainlist()) do
	if name == "M68K BUS" or name == "ARM9 System Bus" or name == "Z80 BUS" then domain = name end
	-- The PlayStation's bus only takes physical addresses.
	if name == "MainRAM" and emu.getsystemid() == "PSX" then
		domain = name
		addr = addr % 0x200000
		break
	end
	-- This bus too, and it knows nothing of the CPU's caches.
	if name == "RDRAM" and emu.getsystemid() == "N64" then
		domain = name
		addr = addr % 0x20000000
		break
	end
	-- This core has no bus to look at.
	if name == "RAM" and emu.getsystemid() == "WSWAN" then
		domain = name
		break
	end
	-- This one has no bus either, and its RAM starts here.
	if name == "RAM" and emu.getsystemid() == "NGP" then
		domain = name
		addr = addr - 0x4000
		break
	end
	-- Nor has this one. The same RAM is in several places.
	if name == "Work Ram High" and emu.getsystemid() == "SAT" then
		domain = name
		addr = addr % 0x100000
		break
	end
	-- The bus shows no RAM of a cartridge with an SA-1.
	if name == "SA1 BWRAM" and addr >= 0x400000 and addr < 0x440000 then
		domain = name
		addr = addr - 0x400000
		break
	end
end

emu.limitframerate(false)
assert(movie.isloaded(), "no movie loaded")
while movie.mode() == "PLAY" do step() end
local settled = emu.framecount() + tonumber(os.getenv("ACE_SETTLE"))
while emu.framecount() < settled do step() end
for i = 0, tonumber(os.getenv("ACE_LEN")) - 1 do
	out:write(string.format("%02x", memory.read_u8(addr + i, domain)))
end
out:write("\n")
out:close()
client.exitCode(0)
