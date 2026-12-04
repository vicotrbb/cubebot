set -euo pipefail
cd duration
cmp test_duration.py "$EVAL_TASK/hidden/original_test_duration.py"
python3 -m unittest -q
PYTHONPATH="$PWD" python3 -m unittest discover -q -s "$EVAL_TASK/hidden" -p 'test_*.py'
