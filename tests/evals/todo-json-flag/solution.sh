set -euo pipefail
python3 - <<'PY'
from pathlib import Path
path = Path("todo/todo.py")
text = path.read_text()
text = text.replace("import argparse\n", "import argparse\nimport json\n")
text = text.replace(
    '    commands.add_parser("list", help="show every to-do")\n    parser.parse_args()\n    show(read())\n',
    '    listing = commands.add_parser("list", help="show every to-do")\n'
    '    listing.add_argument("--json", action="store_true")\n'
    "    args = parser.parse_args()\n"
    "    if args.json:\n"
    '        rows = [{"title": t["title"], "done": t["done"] == "yes", "due": t["due"] or None} for t in read()]\n'
    "        print(json.dumps(rows))\n"
    "    else:\n"
    "        show(read())\n",
)
path.write_text(text)
PY
