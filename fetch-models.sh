#!/bin/bash
# Gets the models of models.txt into models/ (3.4 GB), from Hugging Face at a fixed
# revision, or from a release (what data/text4.py made), and checks them.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p models
while read -r repo revision file sum name; do
    to="models/$name"
    if ! echo "$sum  $to" | sha256sum --check --status 2>/dev/null; then
        case $repo in
            github:*) from="https://github.com/${repo#github:}/releases/download/$revision/$file" ;;
            *) from="https://huggingface.co/$repo/resolve/$revision/$file" ;;
        esac
        curl -fsSL --retry 5 --retry-all-errors -o "$to.part" "$from"
        echo "$sum  $to.part" | sha256sum --check --status || { echo "$to: not what was expected" >&2; exit 1; }
        mv "$to.part" "$to"
    fi
done < models.txt
