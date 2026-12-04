set -euo pipefail
cd logs
cat > top_ips.py <<'PY'
import collections, re, sys

LINE = re.compile(r'^(\S+) \S+ \S+ \[[^\]]+\] "[^"]*" (\d{3}) ')
counts = collections.Counter()
for line in open(sys.argv[1]):
    match = LINE.match(line)
    if match and match.group(2).startswith("5"):
        counts[match.group(1)] += 1
for ip, count in sorted(counts.items(), key=lambda item: (-item[1], item[0]))[:5]:
    print(ip, count)
PY
python3 top_ips.py access.log > top_ips.txt
