#!/usr/bin/env bash
# The tool `test-starts`: how long each test program of the workspace
# takes to start, the first time and the second, one line for each.
# Declared in .osiris/tools.toml (docs/project-rules.md, Tools) and run
# with `ris tool test-starts [cargo arguments]`.
#
# It builds the test programs with `cargo test --no-run` and the
# arguments it is given (with none, `--workspace`; with `-p ris`, one
# crate's), then starts each program twice with `--list`, which lists
# its tests and runs none, so what is timed is the start. A program file
# just linked can start far more slowly the first time it runs than
# after (crates/ris/Cargo.toml gives a measurement), so the first start
# timed here is a program's first only where this build linked it: run
# it after a change to the code to see that one. Times are wall-clock
# seconds as bash's `time` reports them, which is why this is a bash
# script: POSIX sh has no timer finer than a second. It reads no
# process list; docs/project-rules.md, under Tools, says why.
set -eu

if [ "$#" -eq 0 ]; then
    set -- --workspace
fi

# How long `$1 --list` takes, in seconds, with a note where it fails.
start() {
    local TIMEFORMAT=%R
    if ! { time "$1" --list </dev/null >/dev/null 2>&1; } 2>&1; then
        printf ' (it exited other than zero)'
    fi
}

built=$(cargo test --no-run "$@" 2>&1) || {
    printf '%s\n' "$built"
    exit 1
}

# cargo names each program it built on a line of its own:
#   Executable unittests src/lib.rs (target/debug/deps/ris-<hash>)
printf '%s\n' "$built" |
    sed -n 's/^ *Executable \(.*\) (\(.*\))$/\2|\1/p' |
    while IFS='|' read -r program source; do
        first=$(start "$program")
        second=$(start "$program")
        printf '%s (%s): first start %ss, second %ss\n' "$source" "$program" "$first" "$second"
    done
