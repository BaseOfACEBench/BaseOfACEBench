# Publishing to YouTube

```sh
nix run .#grader -- grade <task> <submission> --save results/
nix run .#grader -- render <task> results/ out.mp4 --by "Claude Opus 5.5 / 5.6 + limited human guidance"
nix run .#upload -- out.mp4
```

The last command only prints the title and description. Add `--upload` to upload
the video. It is private unless you pass `--privacy unlisted` or `--privacy public`.

**The solve must be public first.** Between the second and third command, add it to
[the solves repo](https://github.com/BaseOfACEBench/solves) with its `solves.py add`,
giving it `out.json`, and push. The uploader looks there for the solve with the
video's ROM and exact time, and links to it in the description. Without exactly one
match it refuses to upload, even as private. If you render the video again with
another payload, the time can change, so add the solve after the final render.

- **Title:** `Game (Platform, Region) Any% / ACE TAS in 2:41:44.201`, with the revision
  if there is one. These come from [the task](runs.md). The time runs from power-on until the payload first runs.
- **World record:** `--world-record` puts `[WR]` at the start of the title. Nothing
  checks the claim.
- **Author and date of the solve:** from `--by` and `--solved-on YYYY-MM-DD`, or else from
  the solve's `solve.json` in the solves repo.
- **Chapters:** "Power-on", then "Glitch starts in 30 seconds" before the movie's
  [`ACE start` subtitle](rendering.md), then "Arbitrary code execution" when the payload
  runs, which the grader measures. If `ACE start` is in the first 40 seconds, the second
  chapter comes 30 seconds before the payload runs instead. YouTube only shows chapters if
  there are at least 3, each 10 seconds or longer, so short videos get none.

`render` writes these facts to `out.json`, next to the video. Only a graded,
successful solve can be uploaded. A video with your own payload counts if you
rendered it with `--results`. The time is the one in the video, which can differ
a little from the graded one, because payloads differ.

## Changing a published video

After a new world record, or a change to the text that the uploader writes, change the title
and description of the old video. This needs only the `out.json` from its render, and its
`video_url` in the solves repo.

```sh
nix run .#upload -- out.json --edit                              # Shows what would change
nix run .#upload -- out.json --edit --apply                      # Changes it
nix run .#upload -- out.json --edit --no-world-record --apply    # Also removes [WR]
```

`[WR]` stays as it is unless you pass `--world-record` or `--no-world-record`. Changes that you
made by hand to the title or description are lost, so look at the first command's output. The
privacy, tags and everything else stay.

The first `--edit` asks you to sign in again, because uploading can't change videos. Google has no
permission for only this: the new sign-in could also delete videos, although this program
never does. It is kept apart, in `~/.config/ace-upload/edit-token.json`.

## video.json

A submission can include this file. The model writes it. It never affects the
verdict.

```json
{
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
2. Set up the OAuth consent screen. Add the account that will upload as a test user,
   or Google refuses the sign-in. Then create an OAuth client of type "Desktop app".
3. Save its JSON file as `~/.config/ace-upload/client_secret.json`.
4. The first `--upload` opens a browser. Sign in, then choose the channel.

`nix run .#upload -- --check-sign-in` says whether that sign-in still works. If not, the next
`--upload` opens the browser again.

The sign-in is kept in `~/.config/ace-upload/token.json`. It can upload videos but
not read or delete them. YouTube only accepts videos longer than 15 minutes from
[verified accounts](https://support.google.com/youtube/answer/71673).

Google blocks this for accounts with Advanced Protection. Use a second account, as a
manager of the channel's Brand Account:

1. In YouTube Studio, go to Settings, Permissions, and opt out of permissions in
   YouTube Studio. Google says that people invited there can't use the YouTube APIs.
2. In the [Brand Account](https://myaccount.google.com/brandaccounts), choose Manage
   permissions and invite the second account as a manager.
