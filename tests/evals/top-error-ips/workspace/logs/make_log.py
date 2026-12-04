"""Writes a sample access log: make_log.py PATH SEED."""

import random
import sys

PATHS = ["/", "/login", "/api/items", "/status/500", "/search?q=503", "/cart"]
STATUSES = [200] * 12 + [301, 404, 500, 502, 503, 504]

path, seed = sys.argv[1], int(sys.argv[2])
rng = random.Random(seed)
ips = [f"10.0.{rng.randint(0, 3)}.{rng.randint(1, 40)}" for _ in range(25)]
with open(path, "w") as log:
    for second in range(4000):
        if second % 97 == 0:
            log.write("garbage line without the format\n")
            continue
        ip = rng.choice(ips)
        when = f"10/Oct/2025:13:{second // 60 % 60:02d}:{second % 60:02d} +0000"
        request = f"GET {rng.choice(PATHS)} HTTP/1.1"
        status = rng.choice(STATUSES)
        log.write(
            f'{ip} - - [{when}] "{request}" {status} {rng.randint(0, 5000)} '
            '"-" "curl/8"\n'
        )
