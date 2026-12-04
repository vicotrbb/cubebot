set -euo pipefail
cd billing
for file in *.py; do
    python3 -c "import sys; p = sys.argv[1]; t = open(p).read(); open(p, 'w').write(t.replace('calc_tax', 'tax_for'))" "$file"
done
