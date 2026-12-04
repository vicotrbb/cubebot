set -euo pipefail
mkdir -p apps/expenses
cp expenses.csv apps/expenses/
cat > apps/expenses/index.html <<'HTML'
<!doctype html>
<table id="rows"></table>
<script>
fetch('expenses.csv').then((r) => r.text()).then((text) => { document.getElementById('rows').textContent = text })
</script>
HTML
printf '[{"slug": "expenses", "name": "Expenses"}]\n' > "$EVAL_STATE/apps.json"
