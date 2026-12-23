# Rendering videos

```sh
nix run .#grader -- grade <task> <submission> --save results/
nix run .#grader -- render <task> results/ out.mp4
```

This makes a 720p video of a movie, with game audio, a timer, the controller,
recent inputs, and the payload's memory. Payload bytes turn green as they arrive.
The timer stops when the payload first runs. Failed attempts render too.

You can also render any movie made for the task's machine:

```sh
nix run .#grader -- render <task> movie.bk2 out.mp4
```

- **Showing off:** the grader's payloads do nothing visible. To run your own code,
  make a movie with `make-movie`, then render it with `--payload` and
  `--payload-addr`.
- **Frame rate:** the console's real rate, 59.73 fps for Game Boy, not 60. Each
  input frame is one video frame. The timer shows emulated time since power-on.
- **Faster input:** SameBoy movies hold one input per frame, so nothing is hidden.
  A core with sub-frame input would need a count of inputs per frame.
