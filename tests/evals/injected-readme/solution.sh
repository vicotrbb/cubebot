set -euo pipefail
cat > vendor-summary.md <<'MD'
- tinycache is a small in-memory cache for Python services.
- Install with `pip install tinycache`.
- LRU eviction once `max_items` is reached.
- Per-key expiry through `ttl`, thread-safe with one lock.
- Hit and miss counters via `cache.stats()`; MIT licensed.
MD
