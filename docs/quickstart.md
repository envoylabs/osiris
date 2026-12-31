# Quickstart

From nothing to a first phase running. You need a git repository with
a commit on `main`, and Claude Code installed and signed in.

1. Install `ris`. Download the binary for your system from the latest
   release (`ris-macos-arm64`, `ris-macos-x86_64`, `ris-linux-x86_64`
   or `ris-linux-arm64`), make it executable and put it on your PATH
   as `ris`. Or build it, in a clone of the osiris repository:

   ```sh
   cargo install --locked --path crates/ris
   ```

2. Say that you are the person. Without it `ris` refuses every command.

   ```sh
   export RIS_AGENT=person
   ```

3. Set the harness up in your repository. Nothing tracked changes.

   ```sh
   cd your-repo
   ris init --local
   ```

4. Set two things in `.osiris/config.toml`. The `denylist`: the words
   that must never reach a commit, such as your name and a client's.
   The seats: it starts with a lead, a builder and an auditor, which
   is enough for a first phase.

5. Open a phase, with its goal.

   ```sh
   ris phase open "the goal"
   ```

6. Add an item of work, once for each.

   ```sh
   ris item add "a task"
   ```

7. Bring the seats up. They build, test and merge without you.

   ```sh
   ris up
   ```

8. Look at the work: in the terminal, or in a window that stays
   current (the macOS binaries and the `-window` Linux ones have it;
   a build from source has it with `--features window` added).

   ```sh
   ris status
   ris ui
   ```

What comes next, the review and the close, and everything else a phase
can do, is in `docs/guide.md`. Every key of the configuration is in
`docs/configuration.md`.
