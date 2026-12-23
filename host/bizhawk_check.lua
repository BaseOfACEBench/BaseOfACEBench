-- Plays the loaded movie to its end, runs a few more frames, then dumps memory.
local out = assert(io.open(os.getenv("ACE_OUT"), "w"))
local addr = tonumber(os.getenv("ACE_ADDR"))
emu.limitframerate(false)
assert(movie.isloaded(), "no movie loaded")
emu.frameadvance()
assert(io.open(os.getenv("ACE_ALIVE"), "w")):close() -- Tells the script we got going.
while movie.mode() == "PLAY" do emu.frameadvance() end
client.unpause() -- BizHawk pauses when a movie ends.
for _ = 1, tonumber(os.getenv("ACE_SETTLE")) do emu.frameadvance() end
for i = 0, tonumber(os.getenv("ACE_LEN")) - 1 do
	out:write(string.format("%02x", memory.read_u8(addr + i, "System Bus")))
end
out:write("\n")
out:close()
client.exitCode(0)
