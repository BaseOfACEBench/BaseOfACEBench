# Publishing to YouTube

```sh
nix run .#grader -- grade <task> <submission> --save results/
nix run .#grader -- render <task> results/ out.mp4
nix run .#upload -- out.mp4 --model "Claude Opus 5.6 + limited human guidance" --solve-url https://...
```

The last command only prints the title and description. Add `--upload` to upload
the video. It is private unless you pass `--privacy unlisted` or `--privacy public`.

- **Title:** `Game (Platform, Region) Any% / ACE in 2:41:44.201`, with the revision
  if there is one. These come from [the task](runs.md). The time runs from power-on until the payload first runs.
- **Date of the solve:** the day it was graded, in UTC. If you graded it again
  later, pass the real date with `--solved-on YYYY-MM-DD`.
- **Chapters:** power-on, 30 seconds before the ACE inputs start, and the first
  input that depends on the payload. YouTube only shows chapters if there are at
  least 3, each 10 seconds or longer, so short videos get none.

`render` writes these facts to `out.json`, next to the video. Only a graded,
successful solve can be uploaded. A video with your own payload counts if you
rendered it with `--results`. The time is the one in the video, which can differ
a little from the graded one, because payloads differ.

## video.json

A submission can include this file. The model writes it. It never affects the
verdict.

```json
{
  "ace_start_frame": 475694,
  "method": "How the exploit works, in a few sentences.",
  "credits": ["Whose inputs, research or tools it used, one per line."]
}
```

`method` can have 2,000 characters, and each of up to 10 credits 300. They can't
contain `<`, `>` or times such as `1:23`. If the file is not usable, the grade
report says why in `video_error`. Read the text before you publish it: nobody has
checked that it is true.

## First-time setup

1. In the [Google Cloud console](https://console.cloud.google.com/), make a project
   and enable the YouTube Data API v3.
2. Set up the OAuth consent screen, then create an OAuth client of type "Desktop app".
3. Save its JSON file as `~/.config/ace-upload/client_secret.json`.
4. The first `--upload` opens a browser. Choose the channel's account.

The sign-in is kept in `~/.config/ace-upload/token.json`. It can upload videos but
not read or delete them. YouTube only accepts videos longer than 15 minutes from
[verified accounts](https://support.google.com/youtube/answer/71673).
