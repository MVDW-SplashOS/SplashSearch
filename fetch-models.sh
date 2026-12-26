#!/bin/bash
# Gets the models of models.txt into models/ (474 MB), from Hugging Face at a fixed
# revision, and checks them.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p models
while read -r repo revision file sum; do
    to="models/${file##*/}"
    if ! echo "$sum  $to" | sha256sum --check --status 2>/dev/null; then
        curl -fsSL --retry 5 --retry-all-errors -o "$to.part" "https://huggingface.co/$repo/resolve/$revision/$file"
        echo "$sum  $to.part" | sha256sum --check --status || { echo "$to: not what was expected" >&2; exit 1; }
        mv "$to.part" "$to"
    fi
done < models.txt
