import argparse
import json
import sys

from .grade import grade
from .submission import InvalidSubmission, Submission
from .task import InvalidTask, Task, prepare


def main():
    parser = argparse.ArgumentParser(prog="acekit")
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("prepare", help="add your ROM and BIOS files to a task definition")
    p.add_argument("definition", help="directory containing task.json")
    p.add_argument("output", help="task directory to create")
    p.add_argument("--rom", required=True)
    p.add_argument("--bios", help="for consoles that need one")

    p = sub.add_parser("grade", help="test a submission with fresh random payloads")
    p.add_argument("task", help="directory containing task.json")
    p.add_argument("submission", help="submission directory or tar file")
    p.add_argument("--save", metavar="DIR", help="keep the payloads, movies and report")

    p = sub.add_parser("make-movie", help="run a submission on a payload of your choice")
    p.add_argument("task")
    p.add_argument("submission")
    p.add_argument("payload", help="machine code file")
    p.add_argument("output", help=".bk2 file to write")

    p = sub.add_parser("render", help="make an annotated video of a movie")
    p.add_argument("task")
    p.add_argument("movie", help=".bk2 file, or a directory made by `grade --save`")
    p.add_argument("output", help="video file to write (.mp4)")
    p.add_argument("--payload", help="payload file, to show it arriving and running")
    p.add_argument("--payload-addr", type=lambda s: int(s, 16), help="such as 0xD000")

    p.add_argument("--start", type=int, default=0, metavar="FRAME",
                   help="skip ahead: long movies take a long time to render")
    p.add_argument("--results", metavar="DIR",
                   help="made by `grade --save` for the same solve, to publish a movie with your own payload")
    p.add_argument("--by", help="who made the exploit, to show in the video")
    p.add_argument("--segment", type=int, default=3000, metavar="FRAMES",
                   help="frames drawn by one process (default: 3000)")

    args = parser.parse_args()
    try:
        if args.command == "prepare":
            prepare(args.definition, args.output, args.rom, args.bios)
            return
        task = Task.load(args.task)
    except InvalidTask as e:
        sys.exit(str(e))
    if args.command == "grade":
        report = grade(task, args.submission, args.save)
        print(json.dumps(report, indent=2))
        sys.exit(0 if report["solved"] else 1)
    elif args.command == "make-movie":
        with open(args.payload, "rb") as f:
            payload = f.read()
        try:
            submission = Submission(args.submission)
            payload = submission.fit(payload, task)
        except InvalidSubmission as e:
            sys.exit(str(e))
        movie = submission.solve([payload], task)[0]
        if movie is None:
            sys.exit("solve did not produce a movie")
        with open(args.output, "wb") as f:
            f.write(movie)
    else:
        from .render import render  # Needs ffmpeg and Pillow, unlike grading.

        render(task, args.movie, args.output, args.payload, args.payload_addr, args.start,
               args.segment, args.results, args.by)


if __name__ == "__main__":
    main()
