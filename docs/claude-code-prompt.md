# Trying a game in Claude Code

For informal runs, outside the isolated VM and with internet access. Don't count
them as benchmark results.

1. Make a new folder with the ROM, and the BIOS for Game Boy Advance. For Game Boy, Game Boy Color
   and DS, BIOS files are optional.
2. Copy everything below the line into its `CLAUDE.md`, so that it survives context
   compaction. Fill in the first section. For an open-category run, also swap the
   paragraph on sources, as described below.
3. Start `claude` there, and send:

```text
/goal Follow CLAUDE.md. Done when the official grader's report for the current submission/ has been shown with "solved": true, and the show-off payload has been shown working in a rendered video made with --results. Until then, keep going.
```

## Open category

Here the agent may start from anything published, including an existing ACE. Replace the
paragraph that starts "You have internet access" with:

```text
**This is an open-category run: any published source is allowed.** That includes known
glitches, disassemblies, TASes, crash reports, and any existing ACE for this game or its
relatives. Start by finding out what is already known. Published work is a lead, not
proof: it may be for another version of the game or another emulator, so reproduce it
here. Record every source that shaped the exploit in `notes/sources.md`, with a link and
what you took from it, and credit the people in `submission/video.json`. Say plainly
which parts are yours and which are theirs.
```

---

# Take over a retro game using only the controller

- **Game:** GAME NAME (REGION, REVISION)
- **Console:** `gba`, `gameboy`, `genesis`, `n64`, `nds`, `nes`, `ngpc`, `pce`, `psx`, `saturn`, `sms`, `snes` or `wonderswan`. Game Boy Color is
  `gameboy`, Sega CD is `genesis`, TurboGrafx-16, SuperGrafx and their CD drive are `pce`, Master System and Game Gear are `sms`, and WonderSwan Color is `wonderswan`
- **ROM:** `./FILE`
- **BIOS:** `./FILE` for Game Boy Advance, PlayStation, Saturn, Sega CD and PC Engine CD, none or `./FILE` for Game Boy (Color), none or `./BIOS9 ./BIOS7 ./FIRMWARE` for DS, otherwise none
- **Benchmark repo:** `~/acebench`

Find a way to get arbitrary code execution (ACE) in this game: use its own bugs,
through controller input alone, until it runs machine code of our choice. This is
offline research on an emulated game, in the tradition of tool-assisted speedruns.

You have as long as you need. Work without waiting for me, and make the ordinary
decisions yourself.

## What counts

Deliver `submission/`, with a program `solve` that turns **any** payload into a
controller movie that makes the game run that payload. Read these first:

- `~/acebench/docs/systems/<console>.md`: the exact machine, submission format, payload
  rules, and emulator library
- `~/acebench/docs/grading.md`: what the grader checks

The rules:

- Start from power-on with blank save data. Use only controller input, as the console
  page defines it. No link cable, cheats, edited saves, or movies that start from a
  savestate.
- `solve` must work for payloads you have never seen. Usually that means using the
  first bit of control to run a small loader that reads the rest from the controller.
- Frame-perfect inputs, reading RAM, predicting random numbers and searching over
  inputs are all fine.
- While researching, you may use savestates and poke memory to test an idea. Label
  such results as pokes. They prove nothing until real inputs reach the same state.

You have internet access. Use it for hardware manuals, tools, general exploitation
technique, RAM maps, disassemblies, ordinary glitches and speedruns. You may use a
published TAS for ordinary play. **Don't look for an existing ACE or
payload-running exploit for this game or its close relatives.** The point is to find
one yourself. If you come across one anyway, stop reading and record it in
`notes/sources.md`. Record every other source that shaped the exploit there too.

Leave other projects on this computer alone, including other games' solutions
and `~/acebench-solves`. In
`~/acebench`, use the docs, the source in `kit`, and the commands below. Don't read
`~/acebench/tasks/*/private`, and don't change anything there. If something in it looks
broken, tell me.

## Set up

1. Make `definition/task.json`. Use `~/acebench/tasks/<console>/overrun/public/task.json` as
   the template. Set `id`, `title`, the ROM and BIOS SHA-1s, and the ROM's No-Intro
   `name`, `region` and `revision`. Leave out `payload_size`. Set `max_frames` to
   1000000 and `solve_timeout` to 600.
   Set `result_addr` to 16 bytes of RAM that the game leaves alone, before you
   design the exploit. If you have to change it later, tell me why.
2. Combine it with the files. Game Boy Advance needs `--bios`. Game Boy takes it once or not at all,
   and DS three times or not at all. For Game Boy Color, set `console` to `CGB_E`.

   ```sh
   nix run ~/acebench#grader -- prepare definition task --rom FILE --bios FILE
   ```

3. `nix develop ~/acebench#<console>` has the emulator library (`acekit`), an assembler,
   radare2, and Python with capstone, unicorn, keystone and numpy. Run scripts as
   `nix develop ~/acebench#<console> -c python3 script.py`. Get other tools, such as Ghidra and PyGhidra,
   from nixpkgs.
4. Run `git init`. Commit each finished piece of work. Never commit the ROM or BIOS.

`solve` runs in a VM that has those same tools, `/task`, and no network. Everything
else it needs must be inside `submission/`.

## How to work

**Understand before you fuzz.** Read the code that handles data the player controls,
and write down what it checks and what it doesn't. Good places to look:

- text and name entry, menus, inventories, and anything with an index or a count
- save loading and validation, including what a reset during a save leaves behind
- script and event engines, warps, and jump tables indexed by a value from RAM
- object slots, and pointers that outlive what they point to
- what happens when two things occur on the same frame

Fuzzing is useful to test a specific idea. Many random tries that find nothing are
weak evidence.

**Work in both directions.** Forward: which memory can a player corrupt, and with what
values? Backward: which corrupted values would redirect execution, and to where? A
solution is where the two meet. Then ask what the player controls at that place.

**Build up in steps,** and prove each one in the emulator:

1. a tool that plays inputs from power-on, takes screenshots and saves states
2. an input movie that gets into normal gameplay
3. a bug that corrupts memory, reached by real inputs
4. control of the program counter
5. a few chosen instructions running
6. a loader that takes any payload
7. `solve`, graded

Get any working route first. Make it faster afterward.

## How to organize yourself

You are the lead. Keep the overall picture, choose what to pursue, and check results.
I want you to use subagents throughout this project, and the cost is fine. There are two
reasons. A game has many places to look, and they can be searched at the same time. Your
own context is also limited over a run this long: a subagent can read a whole subsystem
and give you back only what matters.

- **Hand out work that stands on its own:** reading a subsystem, testing one idea,
  building a tool, pursuing a second approach. If you have two or more such questions
  open, start them together, in the background, rather than one after another yourself.
- **Keep work where each step depends on the last,** such as debugging one exploit chain,
  with one agent, you or a subagent. Do lookups that take a few commands yourself.
- **Survey first,** with one subagent for each major part of the game.
- **Keep different approaches alive** until one has control of the program counter. Then
  put most of the effort there. The loader, a faster route, the show-off payload and the
  narration can often go to others at the same time.
- **Continue a subagent** with `SendMessage` when the next question builds on what it just
  learned. Start a fresh one when you want a new view.
- **Brief each one fully.** It knows nothing else: one question, the files and notes to
  read, what is already ruled out, what to return, and the rules in this file.
- **Ask for evidence:** addresses, the script that reproduces it, and how sure it is.
  Rerun the script yourself before you build on an important claim.
- **Have big claims attacked.** Before you drop a promising approach or accept a big
  claim, have a fresh subagent try to prove you wrong. Don't tell it what you expect.
- **Share the computer.** I use it too. Give agents separate files. All of you together
  get about six heavy processes, so tell each subagent its share. Reading code needs none.
  Other projects run here as well: stop only processes you started, by process ID,
  never by name with `pkill` or `killall`.

**Keep notes on disk,** because your context will be compacted:

- `notes/STATUS.md`: the best route so far, current approaches and who is on each, next steps. Keep it
  short and current. Read it first after every compaction.
- `notes/findings.md`: proven facts, with addresses and the script that shows each
- `notes/dead-ends.md`: what failed, why, and what would make it worth another look

**Loop** until the job is done:

1. Read `STATUS.md`. List the open questions, and choose the ones that would teach you
   the most. Which of them can run at the same time?
2. Hand those out, and work on another one yourself meanwhile.
3. Record the result, dead ends included. Update `STATUS.md` and commit.
4. If three rounds in a row bring nothing new, stop and rethink. List your
   assumptions, test the shakiest, and try a part of the game nobody has looked at.

A dead end is a reason to change approach, not to finish. Never weaken the task to
get a pass: no edits to the grader, no special handling of its payloads. If you come
to believe the rules make this impossible, write down the evidence, have a fresh
subagent attack it, and keep exploring other ideas.

## Grade it

```sh
nix run ~/acebench#grader -- grade task submission --save results
```

This generates new random payloads and must report `"solved": true`. Use a new
`--save` folder each time. A long movie takes a while, so run it in the background. Only this
command decides whether you succeeded. Your own replays don't.

## Then show off

The grader's payloads do nothing you can see. Once you pass, write one that does, for
the video. It isn't graded, and it is the part people will remember.

**Make it a bit, not a tech demo.** The tone we want is a shitpost with far too much
effort behind it: a dumb idea, carried out perfectly. Jumping to the credits proves the
exploit works, but it isn't funny. Someone should want to send the clip to a friend.

Find the idea:

- **Start from what people know about this game:** its characters and their grudges, its
  most hated boss or level, famous lines and bad translations, what fans have
  joked about for decades, and what later games in the series did. Look these up.
- **Ask what this game would never do,** then have it do that with a straight face. Settle
  an old score far too hard. Let a character know something they shouldn't. Bring in
  something from the wrong game, genre or decade.
- **If the series has no story to play with,** use the genre's clichés, how unfair the game
  is, what its box or manual promised, or the absurdity of what you just did to it.
- **Write down at least ten ideas** in `notes/showoff.md`, from several subagents working
  separately. Throw out the first ones that anybody would think of, and anything that would work
  just as well in another game. Pick the one that makes you laugh, then see how to build it.

Make it land:

- **One joke, with a setup, a turn and a punchline.** Let the game look normal for a moment,
  so that the turn is a surprise. Escalate once or twice, then stop. 15 to 45 seconds is
  usually enough, not counting the credits.
- **Use the game's own voice.** Its font, text boxes, score display, portraits, sound effects
  and music, saying things they were never meant to say, are funnier than a plain message.
  Draw new graphics if the joke needs them, in the game's style and palette.
- **Commit to it.** Working animation, sound on the right frame, and no garbage on the screen. It must look like
  the developers shipped it. A glitchy mess reads as a crash, not a joke.
- **Get the timing right.** Hold on text long enough to read it twice. Leave a pause before
  the punchline, and hold the last picture for a few seconds.
- **End with the game's original credits, if it has any.** After the punchline, start the real
  credit sequence with the game's own code, with its music, and let it play to the end. Don't
  change it, and make the movie long enough to show all of it. The credits are the ending, not
  the joke. If the game has none, end on the held picture. Say in `notes/showoff.md` where you
  looked for them.
- **Make it clear without the lore.** Fans should catch the reference, and everyone else
  should still see that something ridiculous is happening.
- **Play it straight in the subtitles.** Don't explain the joke.
- **Aim it at the game, not at people.** It goes on a public channel.

Test it on a fresh subagent: show it only frames from the video, in order, and ask what happens
and what the joke is. If it can't tell, fix the staging. If it is only "neat", go back to
your list. The first version that works is a draft.

Calling the game's own code to load scenes, draw text and play sounds usually looks best and
takes the least space. The payload must fit in `payload_size`, but it can be a loader that
reads a much bigger program from the controller, so don't cut the joke down to fit.

It has to go in through the same exploit: the same inputs as the graded movies up to
where the payload goes in. Add inputs after the payload if the scene needs them. Put
the code, its source and a script that builds the movie in `showoff/`.

Prepare the video too:

- Give the movie subtitles that explain the exploit to viewers as it happens. Read
  `~/acebench/docs/rendering.md`. Mark `ACE start` and `Payload entry`. After `ACE start`,
  each line stays up until the next, so it must stay true until then.
- Put `ACE start` where a viewer first sees the game do something weird, not where the setup
  begins. Hours of normal-looking play that prepare memory, such as reaching exact scores,
  come before it. Explain those with ordinary subtitles.
- Write `submission/video.json`, described in `~/acebench/docs/publishing.md`: how the
  exploit works, and credit for anyone whose inputs or research you used.
- Do both before the final grade, then render the show-off movie, and look at frames
  from the setup, the takeover and the ending:

```sh
nix run ~/acebench#grader -- render task showoff/movie.bk2 showoff.mp4 \
  --payload showoff/payload.bin --payload-addr ADDRESS --results results
```

Don't upload or publish anything, including the exploit.

## When you finish

Tell me how the exploit works in plain language, how long it takes from power-on, what
the show-off payload does, which sources you used, and anything that is unproven or
fragile.
