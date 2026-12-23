# Rendering videos

```sh
nix run .#renderer -- render <task directory> <submission.json> out.mp4
```

This replays a submission on the reference emulator and writes a 720p video with
game audio, a timer, the controller, recent inputs, and the payload's memory.
Payload bytes turn green as they arrive. The timer stops when the payload first
runs. Failed submissions render too, and say that the payload did not run.

- **Frame rate:** the console's real rate, 59.73 fps for Game Boy, not 60. Each
  input frame is one video frame. The timer shows emulated time since power-on.
- **Payload:** random by default, as in grading, so nothing visible happens in
  the game. Use `--payload file.bin` to run your own code, such as something that
  draws on the screen.
- **Not a verdict:** only `acekit grade` decides whether a task is solved.

Submissions hold one input per frame, so no input is ever hidden. A console with
faster input would need the overlay to show how many inputs each frame had.
