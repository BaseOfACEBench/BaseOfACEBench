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
    args = parser.parse_args()
    with open(args.submission) as f:
        report = grade(Task.load(args.task), f.read())
    print(json.dumps(report, indent=2))
    sys.exit(0 if report["solved"] else 1)


if __name__ == "__main__":
    main()
