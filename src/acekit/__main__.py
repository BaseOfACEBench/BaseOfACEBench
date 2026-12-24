"""The `render` command. The others are in kit/src/main.rs."""

import argparse
import sys

from .render import render
from .task import InvalidTask, Task


def main():
    p = argparse.ArgumentParser(prog="acekit render", description="make an annotated video of a movie")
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

    args = p.parse_args()
    try:
        task = Task.load(args.task)
    except InvalidTask as e:
        sys.exit(str(e))
    render(task, args.movie, args.output, args.payload, args.payload_addr, args.start,
           args.segment, args.results, args.by)


if __name__ == "__main__":
    main()
