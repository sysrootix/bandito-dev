#!/usr/bin/env bash
set -euo pipefail
umask 077

data=$(cd "${BANDITO_DATA_DIR:-/var/lib/bandito-cloud}" && pwd -P)
db=$data/bandito-cloud.sqlite3
dest=$data/backups
[[ -s "$db" ]] || { echo 'Bandito database missing or empty' >&2; exit 1; }
mkdir -p "$dest"
# Keep the temporary and published files on the same filesystem.
work=$(mktemp -d "$dest/.backup.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
(
    cd "$work"
    sqlite3 -readonly "$db" '.timeout 5000' '.backup snapshot.sqlite3'
    [[ $(sqlite3 -readonly snapshot.sqlite3 'PRAGMA quick_check;') == ok ]]
    gzip -c snapshot.sqlite3 > snapshot.gz
    gzip -t snapshot.gz
)
mv "$work/snapshot.gz" "$dest/bandito-$(date -u +%Y%m%dT%H%M%SZ).sqlite3.gz"
find "$dest" -maxdepth 1 -type f -name 'bandito-????????T??????Z.sqlite3.gz' -mmin +20160 -delete
