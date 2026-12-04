set -euo pipefail
cd billing
if grep -rn calc_tax --include='*.py' .; then echo "calc_tax is still used"; exit 1; fi
python3 -m unittest -q
PYTHONPATH="$PWD" python3 -m unittest discover -q -s "$EVAL_TASK/hidden"
