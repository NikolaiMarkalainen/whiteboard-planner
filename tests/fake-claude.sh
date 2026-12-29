#!/bin/sh
# Stands in for Claude Code in the tests.
text=$(cat)
case "$text" in
*SLOW*) exec sleep 30 ;;
*SIGNED-OUT*)
    echo "Not logged in · Please run /login"
    exit 1
    ;;
*)
    echo "Asked with: $*"
    echo "$text" | head -n 1
    ;;
esac
