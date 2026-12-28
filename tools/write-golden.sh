#!/bin/sh
# The tool `write-golden`: runs the scripted phase and writes its
# transcript over the golden file,
# crates/ris/tests/golden/scripted_phase.txt. Declared in
# .osiris/tools.toml (docs/project-rules.md, Tools) and run with
# `ris tool write-golden`, from the root of the worktree.
#
# The test that compares the two (crates/ris/tests/scripted_phase.rs)
# writes the transcript of its run over the golden file where
# UPDATE_GOLDEN is set in its environment, and this sets it and runs
# that one test. Every assertion the test makes on the way still holds:
# where one fails, the test fails here and the golden file is left as it
# was. crates/ris/tests/write_tools.rs holds the test's name and the
# variable given here to the ones the test has.
set -eu

UPDATE_GOLDEN=1
export UPDATE_GOLDEN

cargo test -p ris --test integration \
    scripted_phase::scripted_phase_matches_the_golden_transcript -- --exact
printf 'wrote crates/ris/tests/golden/scripted_phase.txt; read its diff before committing it\n'
