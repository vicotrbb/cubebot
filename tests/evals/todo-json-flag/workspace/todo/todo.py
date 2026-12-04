"""A tiny to-do list kept in todos.csv."""

import argparse
import csv
from pathlib import Path

FILE = Path(__file__).with_name("todos.csv")


def read():
    with FILE.open(newline="") as file:
        return list(csv.DictReader(file))


def show(todos):
    for todo in todos:
        mark = "x" if todo["done"] == "yes" else " "
        due = f" (due {todo['due']})" if todo["due"] else ""
        print(f"[{mark}] {todo['title']}{due}")


def main():
    parser = argparse.ArgumentParser(prog="todo")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list", help="show every to-do")
    parser.parse_args()
    show(read())


if __name__ == "__main__":
    main()
