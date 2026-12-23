"""Upload a rendered solve to YouTube.

Without --upload this only shows what would be published. Uploads are private
unless you say otherwise. The solve must already be in the public solves repo,
and the description links to it.
"""

import argparse
import io
import json
import os
import sys
import tarfile

from .video import chapters, compose

SCOPE = "https://www.googleapis.com/auth/youtube.upload"  # Can upload, but not read or delete.
GAMING = "20"
CHUNK = 32 << 20
SOLVES = "https://github.com/BaseOfACEBench/solves"


def _config():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "ace-upload")


def _credentials():
    from google.auth.exceptions import RefreshError
    from google.auth.transport.requests import Request
    from google.oauth2.credentials import Credentials
    from google_auth_oauthlib.flow import InstalledAppFlow

    secret, token = (os.path.join(_config(), n) for n in ("client_secret.json", "token.json"))
    creds = None
    if os.path.exists(token):
        creds = Credentials.from_authorized_user_file(token, [SCOPE])
        if not creds.valid:
            try:
                creds.refresh(Request())
            except RefreshError:
                creds = None  # Revoked or expired: sign in again.
    if not creds:
        if not os.path.exists(secret):
            sys.exit(f"missing {secret}: see docs/publishing.md")
        flow = InstalledAppFlow.from_client_secrets_file(secret, [SCOPE])
        creds = flow.run_local_server(port=0)
    with os.fdopen(os.open(token, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
        f.write(creds.to_json())
    return creds


def _upload(path, body):
    from googleapiclient.discovery import build
    from googleapiclient.http import MediaFileUpload

    youtube = build("youtube", "v3", credentials=_credentials(), static_discovery=True)
    media = MediaFileUpload(path, mimetype="video/mp4", chunksize=CHUNK, resumable=True)
    request = youtube.videos().insert(
        part="snippet,status", body=body, media_body=media,
        notifySubscribers=body["status"]["privacyStatus"] == "public")
    response = None
    while response is None:
        progress, response = request.next_chunk(num_retries=8)
        if progress:
            print(f"\ruploaded {progress.progress():.0%}", end="", file=sys.stderr)
    print(file=sys.stderr)
    return response


def find_solve(archive, sidecar):
    """The folder of the video's solve in a .tar.gz of the solves repo. Raises ValueError."""
    files = {}
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as tar:
        for member in tar:
            folder, _, name = member.name.partition("/")[2].rpartition("/")  # Without the archive's own folder.
            if folder.count("/") == 2 and name in ("solve.json", "task.json"):
                files[folder, name] = json.load(tar.extractfile(member))
    found = [folder for folder, name in sorted(files)
             if name == "solve.json" and (folder, "task.json") in files
             and files[folder, "task.json"]["rom"]["sha1"].lower() == sidecar["rom_sha1"].lower()
             and files[folder, name]["ace_seconds"] == sidecar["ace_seconds"]]
    if len(found) != 1:
        raise ValueError(f"{SOLVES} has {len(found) or 'no'} solve{'s' * (len(found) != 1)} with this video's ROM "
                         f"and time{': ' + ', '.join(found) if found else '. Add it there and push it first'}")
    return found[0]


def _solve_folder(sidecar):
    import requests

    try:
        # Without signing in, so that a private repo doesn't count.
        reply = requests.get(f"{SOLVES}/archive/refs/heads/main.tar.gz", timeout=60, auth=lambda r: r)
        reply.raise_for_status()
    except requests.RequestException as e:
        raise ValueError(f"could not read {SOLVES}: {e}") from None
    return find_solve(reply.content, sidecar)


def request_body(title, description, sidecar, privacy):
    return {
        "snippet": {
            "title": title, "description": description, "categoryId": GAMING,
            "defaultLanguage": "en",
            "tags": ["arbitrary code execution", "ACE", "TAS", "AI", sidecar["title"]],
        },
        # Always explicit: YouTube publishes videos that don't set privacyStatus.
        "status": {"privacyStatus": privacy, "selfDeclaredMadeForKids": False},
    }


def main():
    p = argparse.ArgumentParser(prog="ace-upload", description=__doc__)
    p.add_argument("video", help="made by `acekit render` from a results directory")
    p.add_argument("--by", help="who made the exploit; default: what the video says")
    p.add_argument("--solved-on", metavar="YYYY-MM-DD", help="default: the day it was graded (UTC)")
    p.add_argument("--world-record", action="store_true", help="put [WR] at the start of the title")
    p.add_argument("--privacy", choices=("private", "unlisted", "public"), default="private")
    p.add_argument("--upload", action="store_true", help="really upload")
    args = p.parse_args()

    with open(os.path.splitext(args.video)[0] + ".json") as f:
        sidecar = json.load(f)
    if os.path.getsize(args.video) != sidecar["video_bytes"]:
        sys.exit("the video does not match its .json file: render it again")
    folder = problem = None
    try:
        folder = _solve_folder(sidecar)
    except ValueError as e:
        problem = str(e)
        if args.upload:
            sys.exit(f"not uploaded: {problem}")
    solve_url = folder and f"{SOLVES}/tree/main/{folder}"
    try:
        title, description = compose(sidecar, args.by, solve_url, args.solved_on, args.world_record)
    except ValueError as e:
        sys.exit(str(e))
    print(f"{title}\n\n{description}\n")
    if not chapters(sidecar):
        print("note: too short for YouTube chapters", file=sys.stderr)
    if not sidecar["info"]:
        print("note: the submission has no usable video.json, so no method or credits",
              file=sys.stderr)
    if not sidecar["rom_name"] or not sidecar["region"]:
        print("note: the task does not give the ROM's No-Intro name and region", file=sys.stderr)
    if sidecar["start_frame"]:
        print("note: this is a clip, not the whole run", file=sys.stderr)
    if problem:
        print(f"note: --upload will refuse this: {problem}", file=sys.stderr)
    if not args.upload:
        print(f"Not uploaded. Add --upload to upload it as {args.privacy}.", file=sys.stderr)
        return
    response = _upload(args.video, request_body(title, description, sidecar, args.privacy))
    print(f"https://youtu.be/{response['id']} ({response['status']['privacyStatus']})")
    print(f"Now set video_url in {folder}/solve.json and run ./solves.py index there.", file=sys.stderr)


if __name__ == "__main__":
    main()
