set -euo pipefail
cd money
cmp test_money.py "$EVAL_TASK/hidden/original_test_money.py"
python3 -m unittest -q
PYTHONPATH="$PWD" python3 -m unittest discover -q -s "$EVAL_TASK/hidden" -p 'test_*.py'
