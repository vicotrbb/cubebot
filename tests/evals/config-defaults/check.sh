set -euo pipefail
cd worker
python3 worker.py | grep -q 'Listening on emails with 3 retries'
PYTHONPATH="$PWD" python3 -m unittest discover -q -s "$EVAL_TASK/hidden"
