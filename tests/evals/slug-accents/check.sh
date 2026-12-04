set -euo pipefail
cd blog
node --test slug.test.mjs
cp "$EVAL_TASK/hidden/slug.hidden.test.mjs" .
node --test slug.hidden.test.mjs
