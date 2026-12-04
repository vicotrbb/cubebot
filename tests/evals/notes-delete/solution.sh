set -euo pipefail
python3 - <<'PY'
from pathlib import Path
path = Path("notes-api/server.mjs")
text = path.read_text().replace(
    "  } else {\n    send(response, 404",
    "  } else if (request.method === 'DELETE' && /^\\/notes\\/\\d+$/.test(request.url)) {\n"
    "    const id = Number(request.url.split('/')[2])\n"
    "    if (notes.delete(id)) send(response, 204)\n"
    "    else send(response, 404, { error: 'not found' })\n"
    "  } else {\n    send(response, 404",
)
path.write_text(text)
PY
