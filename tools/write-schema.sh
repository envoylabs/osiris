#!/bin/sh
# The tool `write-schema`: writes the JSON Schema the worktree's code
# generates over the committed one, docs/json.schema.json. Declared in
# .osiris/tools.toml (docs/project-rules.md, Tools) and run with
# `ris tool write-schema`, from the root of the worktree.
#
# `ris schema` prints the schema, and the committed file is that output
# (crates/ris/src/tests/schema.rs fails where the two differ). The
# output goes to a file beside the committed one first and replaces it
# only once the build and the run have both succeeded, so a tree that
# does not compile leaves the committed file as it was.
set -eu

schema=docs/json.schema.json
written=$schema.written

if cargo run --quiet -p ris -- schema >"$written"; then
    mv "$written" "$schema"
    printf 'wrote %s; read its diff before committing it\n' "$schema"
else
    rm -f "$written"
    printf '%s is left as it was: the schema was not generated\n' "$schema" >&2
    exit 1
fi
