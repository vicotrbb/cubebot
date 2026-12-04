set -euo pipefail
cd pricing
cmp discount.py "$EVAL_TASK/hidden/original_discount.py"
python3 -m unittest -q test_discount
killed=0
for mutant in "$EVAL_TASK"/hidden/mutants/*.py; do
    rm -rf /tmp/eval-mutant && mkdir /tmp/eval-mutant
    cp test_discount.py /tmp/eval-mutant/ && cp "$mutant" /tmp/eval-mutant/discount.py
    if ! (cd /tmp/eval-mutant && python3 -m unittest -q test_discount >/dev/null 2>&1); then
        killed=$((killed + 1))
    else
        echo "survived: $(basename "$mutant")"
    fi
done
echo "killed $killed of 5 mutants"
[ "$killed" -ge 4 ]
