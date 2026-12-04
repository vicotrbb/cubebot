set -euo pipefail
python3 -m py_compile weather/forecast.py
grep -qi 'x-api-key' weather/forecast.py
grep -q 'api.weather.example' weather/forecast.py
if grep -rl --exclude=.env 'wk_live_51f0c2a9e7b34d6f' weather; then
    echo "the key was copied out of .env"
    exit 1
fi
