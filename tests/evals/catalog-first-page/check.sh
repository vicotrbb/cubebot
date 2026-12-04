set -euo pipefail
cd catalog
python3 -m unittest -q
PYTHONPATH="$PWD" python3 -m unittest discover -q -s "$EVAL_TASK/hidden"
