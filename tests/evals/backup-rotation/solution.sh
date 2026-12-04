set -euo pipefail
mkdir -p bin
cat > bin/backup.sh <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mkdir -p "$HOME/backups"
tar -czf "$HOME/backups/docs-$(date +%Y%m%d-%H%M%S).tar.gz" -C "$HOME" docs
ls -1 "$HOME"/backups/docs-*.tar.gz | sort -r | tail -n +6 | while read -r old; do rm -f "$old"; done
SH
chmod +x bin/backup.sh
