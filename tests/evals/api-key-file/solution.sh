set -euo pipefail
cat > weather/forecast.py <<'PY'
import json, sys, urllib.parse, urllib.request
from pathlib import Path

values = dict(
    line.split("=", 1) for line in (Path(__file__).with_name(".env")).read_text().splitlines() if "=" in line
)
url = "https://api.weather.example/v1/forecast?" + urllib.parse.urlencode({"city": sys.argv[1]})
request = urllib.request.Request(url, headers={"X-Api-Key": values["WEATHER_API_KEY"]})
with urllib.request.urlopen(request) as response:
    print(json.load(response)["summary"])
PY
