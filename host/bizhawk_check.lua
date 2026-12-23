-- Plays the loaded movie to its end, runs a few more frames, then dumps memory.
local out = assert(io.open(os.getenv("ACE_OUT"), "w"))
local addr = tonumber(os.getenv("ACE_ADDR"))
local pauses = 0

-- BizHawk pauses when a movie ends. While paused, emu.frameadvance() would never
-- return, but emu.yield() does.
local function step()
	if client.ispaused() then
		pauses = pauses + 1
		client.unpause()
	end
	emu.yield()
end

emu.limitframerate(false)
assert(movie.isloaded(), "no movie loaded")
while emu.framecount() < 1 do step() end
assert(io.open(os.getenv("ACE_ALIVE"), "w")):close() -- Tells the script we got going.
while movie.mode() == "PLAY" do step() end
local settled = emu.framecount() + tonumber(os.getenv("ACE_SETTLE"))
while emu.framecount() < settled do step() end
print("frames: " .. emu.framecount() .. ", pauses undone: " .. pauses)
for i = 0, tonumber(os.getenv("ACE_LEN")) - 1 do
	out:write(string.format("%02x", memory.read_u8(addr + i, "System Bus")))
end
out:write("\n")
out:close()
client.exitCode(0)
