import argparse
import json
import sys

from .grade import Task, grade


def main():
    parser = argparse.ArgumentParser(prog="acekit")
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("grade", help="replay a submission with fresh random payloads")
    p.add_argument("task", help="directory containing task.json")
    p.add_argument("submission", help="submission JSON file")
    p = sub.add_parser("render", help="make an annotated video of a submission")
    p.add_argument("task", help="directory containing task.json")
    p.add_argument("submission", help="submission JSON file")
    p.add_argument("output", help="video file to write (.mp4)")
    p.add_argument("--payload", help="file with the exact payload bytes (default: random)")
    args = parser.parse_args()
    if args.command == "render":
        from .render import render  # Needs ffmpeg and Pillow, unlike grading.

        custom = None
        if args.payload:
            with open(args.payload, "rb") as f:
                custom = f.read()
        with open(args.submission) as f:
            render(Task.load(args.task), f.read(), args.output, custom)
        return
    with open(args.submission) as f:
        report = grade(Task.load(args.task), f.read())
    print(json.dumps(report, indent=2))
    sys.exit(0 if report["solved"] else 1)


if __name__ == "__main__":
    main()
