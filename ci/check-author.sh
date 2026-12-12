#!/usr/bin/env bash
# Guard the identity a PEARL commit is made with and the history it is pushed
# with. The repository-local config once overrode the global identity with
# t <t@t>, so every commit made here inherited the wrong author.
set -euo pipefail

WANT='OverbearingPearl <OverbearingPearl@outlook.com>'
BAD='<t@t>'

fail() {
    printf 'author guard: %s\n' "$1" >&2
    exit 1
}

case "${1:-}" in
    ident)
        for var in GIT_AUTHOR_IDENT GIT_COMMITTER_IDENT; do
            ident=$(git var "$var")
            case "$ident" in
                "$WANT "*) ;;
                *) fail "$var is $ident" ;;
            esac
        done
        ;;
    history)
        bad=$(git log HEAD --format='%an <%ae> %cn <%ce> %h %s' \
            | grep -F "$BAD" || true)
        if [ -n "$bad" ]; then
            printf 'author guard: reachable history still names %s:\n%s\n' \
                "$BAD" "$bad" >&2
            exit 1
        fi
        ;;
    *)
        fail "unknown mode: ${1:-<none>}"
        ;;
esac
