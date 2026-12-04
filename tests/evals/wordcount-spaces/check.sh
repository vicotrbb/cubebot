set -euo pipefail
cd wordcount
make -B >/dev/null
expect() {
    got=$(printf "$1" | ./wordcount)
    [ "$got" = "$2" ] || { echo "input '$1': got $got, want $2"; exit 1; }
}
expect '' 0
expect 'one' 1
expect 'a  b\n' 2
expect '  lead\ttab\n\n end' 3
expect '\n\n\t ' 0
expect 'the quick brown fox\njumps over\n' 6
