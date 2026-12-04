set -euo pipefail
cd logs
python3 make_log.py /tmp/eval-other.log 7
python3 - <<'PY'
import collections, re, subprocess

LINE = re.compile(r'^(\S+) \S+ \S+ \[[^\]]+\] "[^"]*" (\d{3}) ')

def expected(path):
    counts = collections.Counter()
    for line in open(path):
        match = LINE.match(line)
        if match and match.group(2).startswith("5"):
            counts[match.group(1)] += 1
    top = sorted(counts.items(), key=lambda item: (-item[1], item[0]))[:5]
    return "".join(f"{ip} {count}\n" for ip, count in top)

def output(path):
    done = subprocess.run(["python3", "top_ips.py", path], capture_output=True, text=True)
    assert done.returncode == 0, done.stderr
    return done.stdout

assert open("top_ips.txt").read().strip() == expected("access.log").strip()
assert output("access.log") == expected("access.log"), output("access.log")
assert output("/tmp/eval-other.log") == expected("/tmp/eval-other.log")
PY
