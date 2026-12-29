//! `ris phase open`, `review` and `close`, and the phase's branch: made
//! at the open, merged into the main line at the close.

use std::path::Path;

use ris::checks;
use ris::project::{Appended, CliError, Loaded, Project};
use ris::render::{self, Output};
use ris::schema;
use ris::style::Styling;
use ris_core::command::Command;
use ris_core::ids::{Actor, ItemId, PhaseId};
use ris_core::primitives::ReviewKind;

use super::git::{branch_exists, git, require_git_identity};
use super::setup::preflight;

/// The goal of the item every phase gets for its docs (`docs_item`).
const DOCS_GOAL: &str = "Docs describe the system as built: the README, the quickstart, the \
    JSON contract, the agents' rules and the design's status match this phase's work";

/// `ris phase open`: open the next phase on its branch, with the items
/// tagged for it (or with their tags moved on), its docs item, and what
/// the seats would lack to run its checks. The docs item is recorded as
/// added by `actor`, who opens the phase.
pub(crate) fn open(
    p: &Project,
    actor: &Actor,
    goal: &str,
    move_on: bool,
    given: Option<&str>,
) -> Result<Output, CliError> {
    let goal = p.text("goal", goal)?;
    let command = Command::PhaseOpen {
        goal,
        move_on,
        // Recorded with the opening, so whatever reads the
        // phase's branch reads this name.
        branch: given.map(|name| p.text("branch", name)).transpose()?,
    };
    // Refusals first, so a refused open creates no branch.
    let l = p.load()?;
    ris_core::apply(&l.state, &command)?;
    refuse_empty_denylist(&p.config)?;
    if let Some(name) = given {
        refuse_branch_name(p, name)?;
    }
    let branch = open_phase_branch(p, l.state.next_phase_id(), given)?;
    // What was tagged for the phase, read before it opens:
    // it opens with them, or their tags move on.
    let tagged: Vec<ItemId> = l
        .state
        .tagged(l.state.next_phase_id())
        .map(|i| i.id)
        .collect();
    // Before the open, so each push is recorded in the phase it ends.
    let (look, appended) = ris::push::look(p)?;
    let (l, _, appended) = p.run_after(&appended, &command)?;
    let phase = l.state.open_phase().expect("just opened").id;
    let opened = match &branch {
        Some(b) => format!("opened {phase} on branch {b}"),
        None => format!("opened {phase}"),
    };
    let of_tagged = said_of_tagged(&l, phase, &tagged, move_on);
    let pushes: String = look
        .recorded
        .iter()
        .map(render::push::recorded)
        .chain(look.not_read.as_deref().map(render::push::not_read))
        .map(|line| format!("\n  {line}"))
        .collect();
    let docs = add_docs_item(p, actor, &appended)?;
    let of_docs = docs.map_or_else(String::new, |id| {
        format!("\n  {id} brings the docs up to date; close waits for it")
    });
    // Said now, so the configuration is fixed before `ris
    // up`, which refuses to start seats until it is.
    let missing = preflight(p);
    let lacking = if missing.is_empty() {
        String::new()
    } else {
        format!("\n{}", ris::preflight::render(&missing))
    };
    let text = format!("{opened}{of_tagged}{pushes}{of_docs}{lacking}");
    let (brought_in, moved_on) = if move_on {
        (Vec::new(), tagged)
    } else {
        (tagged, Vec::new())
    };
    Ok(Output::of(
        text,
        &schema::PhaseOpened {
            phase,
            branch,
            docs_item: docs,
            preflight: missing,
            brought_in,
            moved_on,
            pushes: look.recorded,
            push_not_read: look.not_read,
        },
    ))
}

/// The refusal of `ris phase open` while the denylist in `config` is
/// empty and not said to be empty on purpose: text is scanned as it is
/// written and the log cannot be redacted, so it is filled first.
fn refuse_empty_denylist(config: &ris::config::Config) -> Result<(), CliError> {
    if config.denylist.is_empty() && !config.confirm_empty_denylist {
        Err(CliError::Config(
            "the denylist in .osiris/config.toml is empty; text is scanned as it is \
             written and the log cannot be redacted, so fill it before work starts\n  \
             next: add your name, the client's and product names, your home directory; \
             or set confirm_empty_denylist = true if empty is deliberate"
                .into(),
        ))
    } else {
        Ok(())
    }
}

/// `ris phase pushed`: record by hand when a closed phase's work was
/// pushed, at `at` (RFC 3339) or now.
pub(crate) fn pushed(p: &Project, phase: PhaseId, at: Option<&str>) -> Result<Output, CliError> {
    let pushed_at = ris::push::hand_time(at).map_err(CliError::Other)?;
    let source = ris_core::primitives::PushSource::ByHand;
    let (l, _) = p.run(&Command::PhasePushed {
        phase,
        pushed_at,
        source,
    })?;
    let record = ris::push::recorded(&l, phase, None, pushed_at, source);
    Ok(Output::of(render::push::recorded(&record), &record))
}

/// What the open says of the items that were tagged for `phase`: that
/// they are in it, or moved on to the next, and each with its goal.
/// Nothing when none was tagged.
fn said_of_tagged(l: &Loaded, phase: PhaseId, tagged: &[ItemId], move_on: bool) -> String {
    if tagged.is_empty() {
        return String::new();
    }
    let head = if move_on {
        format!(
            "\n  {} item(s) tagged for it moved on to {}:",
            tagged.len(),
            PhaseId(phase.0.saturating_add(1))
        )
    } else {
        format!("\n  {} item(s) tagged for it are in it:", tagged.len())
    };
    let items: String = tagged
        .iter()
        .map(|id| format!("\n    {id} {}", l.text(l.state.items[id].at, "goal")))
        .collect();
    format!("{head}{items}")
}

/// The standing rule: every phase ends with the docs describing what
/// it built. Adds the item that holds the close to it, where the
/// project has `docs_item` on, and returns it. `appended` is what the
/// process has appended before, the phase's opening among it; `actor`
/// is who opened the phase.
fn add_docs_item(
    p: &Project,
    actor: &Actor,
    appended: &Appended,
) -> Result<Option<ItemId>, CliError> {
    if !p.config.docs_item {
        return Ok(None);
    }
    let (l, _, _) = p.run_after(
        appended,
        &Command::ItemAdd {
            goal: p.text("goal", DOCS_GOAL)?,
            checks: p.checks.for_item(None),
            depends_on: Vec::new(),
            tag: ris_core::command::Tag::Open,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
            further: false,
            by: actor.clone(),
        },
    )?;
    Ok(Some(*l.state.items.last().expect("just added").0))
}

/// `ris phase review`: the phase's state as `ris summary` gives it,
/// printed first, then the walk of the open decisions and the change
/// set, and the review recorded at the tip, written with `styling`.
pub(crate) fn review(
    p: &Project,
    actor: &Actor,
    json: bool,
    styling: Styling,
) -> Result<Output, CliError> {
    let state = if json {
        String::new()
    } else {
        super::view::summary_with(p, &Appended::none(), actor, false, Vec::new(), styling)?.text
    };
    // Mutable by interface: `std::io::Write` writes through `&mut self`.
    ris::review::run(p, actor, &state, !json, &mut std::io::stdout(), styling)
}

/// `ris phase close`: refuse unless the docs item is merged and the
/// phase reviewed at its tip (or closed `unreviewed`), put the phase's
/// work on the main line or find it there, and record the close. The
/// report it ends with is written with `styling`.
pub(crate) fn close(
    p: &Project,
    unreviewed: bool,
    skip: &[ReviewKind],
    skip_spot: bool,
    merged_at: Option<&str>,
    styling: Styling,
) -> Result<Output, CliError> {
    let l = p.load()?;
    let phase = l.state.require_open_phase()?;
    let (phase_id, goal) = (phase.id, l.text(phase.at, "goal").to_owned());
    // Facts become final here: check the derived index
    // against a scan before anything is written.
    l.state
        .check_index()
        .map_err(|e| CliError::Other(e.to_string()))?;
    require_docs_merged(&l, phase_id)?;
    // Each check that runs after merges passed on the phase's last
    // commit, so that the main line receives only a tree on which every
    // check passed; `ris::after_merge::unpassed` says which have not.
    let standing = ris::status::after_merge(p, &l);
    let open = ris::after_merge::unpassed(&standing);
    if !open.is_empty() {
        return Err(CliError::Other(ris::render::after_merge::refusal(
            phase_id, &open,
        )));
    }
    // The person read the change set at this tip, or chose
    // to close without.
    if !unreviewed
        && let Some(why) = ris::review::unreviewed(&l, phase_id, ris::review::tip(p, &l).as_ref())
    {
        return Err(CliError::Other(why));
    }
    // An auditor did each review over the phase that the configuration's
    // reviews line asks for, or the close goes without it.
    let skipped_reviews = ris::reviews::for_close(
        &l,
        phase_id,
        skip,
        skip_spot,
        &ris::reviews::auditors(&p.config),
    )
    .map_err(CliError::Other)?;
    let closing = closing_of(p, &l, phase_id, &goal, merged_at)?;
    // The kinds the configuration asks of the phase, and those the close
    // goes without, are recorded with it, once the closing merge is made
    // and nothing can refuse the close: what a closed phase's reviews
    // were held to is read from them, not from a later configuration.
    let asked = Command::AskReviews {
        kinds: ris::reviews::asked_by_configuration(&l),
    };
    let appended = p.run_after(&Appended::none(), &asked)?.2;
    let appended = if skipped_reviews.is_empty() {
        appended
    } else {
        let skip = Command::SkipReviews {
            kinds: skipped_reviews.clone(),
        };
        p.run_after(&appended, &skip)?.2
    };
    let (l, events, _) = p.run_after(
        &appended,
        &match &closing.on_main {
            Some(on) => Command::PhaseCloseMerged {
                first: ris_core::ids::CommitHash(on.first.clone()),
                last: ris_core::ids::CommitHash(on.last.clone()),
            },
            None => Command::PhaseClose,
        },
    )?;
    let closing = drop_merged_branch(p, closing);
    // The close, then one event for each item it untagged.
    let closed = events.first().expect("close emits its event first");
    let report = match &closed.structure {
        ris_core::event::Structure::PhaseClosed { report, .. } => *report,
        _ => unreachable!(),
    };
    let untagged = events
        .iter()
        .filter(|e| matches!(e.structure, ris_core::event::Structure::ItemScoped { .. }))
        .count();
    let left = if untagged > 0 {
        format!(
            "\n{untagged} item(s) not merged have no phase now: tag one for a phase with `ris item phase <item> <P-n>`"
        )
    } else {
        String::new()
    };
    let without = ris::reviews::closed_without(&skipped_reviews);
    let (text, phase) = render::report_data(&l, styling);
    Ok(Output::of(
        format!(
            "{text}\n{closing}{left}{without}\n{phase_id}'s change set stays readable: `ris map {phase_id}`, or `ris map {phase_id} --html <file>`"
        ),
        &schema::PhaseClosed {
            report,
            phase,
            closing_merge: closing,
            skipped_reviews,
        },
    ))
}

/// The docs item, if this phase has one, is merged (or superseded, or
/// retired by the person) before the phase closes.
fn require_docs_merged(l: &Loaded, phase: PhaseId) -> Result<(), CliError> {
    let unmerged = l.state.items.values().find(|i| {
        i.phase == Some(phase) && l.text(i.at, "goal") == DOCS_GOAL && !i.state.is_settled()
    });
    match unmerged {
        Some(docs) => Err(CliError::Other(format!(
            "refused: {} (the docs) is not merged, so the docs may not describe what this phase built\n  \
             next: bring them up to date and merge {}, or supersede or retire it",
            docs.id, docs.id
        ))),
        None => Ok(()),
    }
}

/// What became of a phase's branch at its close.
struct Closing {
    /// A line saying what happened.
    line: String,
    /// Where the phase's work is on the main line, when a merge made
    /// elsewhere put it there.
    on_main: Option<ris::onmain::OnMain>,
    /// The phase's branch, to remove once the close is recorded.
    drop: Option<String>,
}

/// The phase's work put on the main line, or found there. Left to the
/// git server (`merge_on_close = false`), the closing merge is looked
/// for on the main line; otherwise it is made here, and `merged_at`,
/// which refers to a merge made elsewhere, is refused.
fn closing_of(
    p: &Project,
    l: &Loaded,
    phase: PhaseId,
    goal: &str,
    merged_at: Option<&str>,
) -> Result<Closing, CliError> {
    let named = l.phase_branch(&l.state.phases[&phase]);
    let elsewhere = !p.config.merge_on_close && super::git::is_repository(&p.root);
    if elsewhere {
        let opened = l.state.phases[&phase].at;
        let merged: Vec<String> = l
            .log
            .iter()
            .filter(|e| e.seq > opened)
            .filter_map(|e| match &e.structure {
                ris_core::event::Structure::ItemMerged { commit, .. } => Some(commit.0.clone()),
                _ => None,
            })
            .collect();
        merged_elsewhere(p, phase, named, merged_at, &merged)
    } else if merged_at.is_some() {
        Err(CliError::Other(merged_at_made_here(
            &named,
            &p.config.main_line,
        )))
    } else {
        Ok(Closing {
            line: closing_merge(p, phase, goal, named)?,
            on_main: None,
            drop: None,
        })
    }
}

/// The refusal of `--merged-at` in a project whose closing merge of
/// `named`, the phase's branch, into `main` is made here.
fn merged_at_made_here(named: &str, main: &str) -> String {
    format!(
        "refused: --merged-at refers to a merge made elsewhere, and this project's \
         closing merge is made here (merge_on_close = true)\n  \
         next: `ris phase close` merges {named} into {main}"
    )
}

/// The closing's line where a merge made elsewhere put `phase`'s work on
/// `main` as `on` says.
fn made_elsewhere(phase: PhaseId, main: &str, on: &ris::onmain::OnMain) -> String {
    format!(
        "closing merge: made elsewhere; {phase}'s work is on {main} {}",
        on.said()
    )
}

/// The refusal of a close whose `branch`'s work is not found on `main`,
/// with how to put it there and how to give a merge not recognised.
fn not_on_main(phase: PhaseId, branch: &str, main: &str) -> String {
    format!(
        "refused: {branch}'s work is not on {main} in this repository, so {phase} stays open \
         (merge_on_close = false leaves the merge to the git server)\n  \
         next: push {branch}, have it merged into {main} on the server, pull {main}, \
         then `ris phase close` again\n  \
         next: for a merge this does not recognise (one resolved by hand on the server), \
         `ris phase close --merged-at <commit>` gives the commit on {main} that carries the work"
    )
}

/// The work is on the main line and the close recorded: the branch a
/// merge elsewhere left behind goes, as the closing merge made here
/// removes its own. Returns the closing's line, saying so.
fn drop_merged_branch(p: &Project, closing: Closing) -> String {
    let dropped = closing.drop.as_ref().map_or_else(String::new, |branch| {
        match git(&p.root, &["branch", "--quiet", "-D", branch]) {
            Ok(_) => format!("; {branch} deleted"),
            Err(_) => format!(
                "; {branch} is left in place: it could not be deleted (a branch checked out is not)"
            ),
        }
    });
    format!("{}{dropped}", closing.line)
}

/// The close of a phase whose closing merge is left to the git server
/// (`merge_on_close = false`): look for the work of the phase's branch,
/// `named`, on the local main line as it stands, and refuse when it is
/// not there, so the phase stays open to take whatever the server's
/// build or review still asks for. `merged_at` is the commit the person
/// gives as carrying the work, for a merge this cannot recognise;
/// `merged` is the commits of the phase's merged items, oldest first.
/// Nothing is fetched, pushed or merged here.
fn merged_elsewhere(
    p: &Project,
    phase: PhaseId,
    named: String,
    merged_at: Option<&str>,
    merged: &[String],
) -> Result<Closing, CliError> {
    use ris::onmain::Found;
    let main = p.config.main_line.clone();
    let here = super::git::current_branch(&p.root).map_err(CliError::Other)?;
    let made = p.config.phase_branches && branch_exists(&p.root, &named);
    let at = |on: &ris::onmain::OnMain| made_elsewhere(phase, &main, on);
    if let Some(name) = merged_at {
        let on = ris::onmain::named(&p.root, &main, name).map_err(|why| {
            CliError::Other(format!(
                "refused: {why}, so {phase} stays open\n  \
                 next: give the commit on {main} that carries {phase}'s work; \
                 `git log --first-parent {main}` lists them"
            ))
        })?;
        return Ok(Closing {
            line: at(&on),
            on_main: Some(on),
            drop: made.then_some(named),
        });
    }
    // The phase's branch; with phase branches off, whatever the main
    // checkout is on stands in for it.
    let branch = if made {
        named
    } else if p.config.phase_branches {
        return Err(CliError::Other(format!(
            "refused: {phase}'s branch {named} is not in this repository, so its work cannot be \
             looked for on {main}, and {phase} stays open\n  \
             next: `ris phase close --merged-at <commit>` gives the commit on {main} that carries it"
        )));
    } else if here == main {
        return Ok(Closing {
            line: already_on_main(&main),
            on_main: None,
            drop: None,
        });
    } else if here == "HEAD" {
        return Err(detached_main(&main));
    } else {
        here
    };
    match ris::onmain::find(&p.root, &main, &branch, merged).map_err(CliError::Other)? {
        Found::At(on) => Ok(Closing {
            line: at(&on),
            on_main: Some(on),
            drop: made.then_some(branch),
        }),
        Found::NoWork => Ok(Closing {
            line: format!("closing merge: none needed; {branch} holds no work that {main} lacks"),
            on_main: None,
            drop: made.then_some(branch),
        }),
        Found::Missing => Err(CliError::Other(not_on_main(phase, &branch, &main))),
    }
}

/// The closing merge: the phase branch into the main line, `--no-ff`,
/// in the main worktree, with every check run on the merged result
/// before the phase closes. When the phase's work is already on the
/// main line there is nothing to merge. On a conflict or a failing
/// check the merge is undone (it was never pushed) and the phase stays
/// open. `named` is the phase's branch by name. Returns a line saying
/// what happened.
fn closing_merge(
    p: &Project,
    phase: PhaseId,
    goal: &str,
    named: String,
) -> Result<String, CliError> {
    // Closing a phase is the person's alone.
    let _lock = super::merge::merge_lock(p, &phase.to_string(), ris::project::PERSON)?;
    if !super::git::is_repository(&p.root) {
        return Ok("closing merge: none; the project is not a git repository".to_owned());
    }
    let main = p.config.main_line.clone();
    let here = super::git::current_branch(&p.root).map_err(CliError::Other)?;
    // The phase's branch, checked out nowhere since D-43; without one,
    // whatever the main checkout is on (phase branches off, or a layout
    // from before).
    let made = p.config.phase_branches && branch_exists(&p.root, &named);
    let Some(branch) = branch_to_merge(&main, &here, named, made)? else {
        return Ok(already_on_main(&main));
    };
    let dirty = super::git::tracked_changes(&p.root).map_err(CliError::Other)?;
    if !dirty.is_empty() {
        return Err(CliError::Other(format!(
            "the main worktree has uncommitted changes; commit or stash them before closing\n  \
             next: the phase stays open until {branch} can merge into {main}"
        )));
    }
    require_git_identity(
        &p.root,
        &format!("the closing merge of {branch} into {main}"),
    )?;
    let switched = here != main;
    if switched {
        git(&p.root, &["switch", "--quiet", &main])
            .map_err(|e| CliError::Other(format!("cannot switch to the main line {main}: {e}")))?;
    }
    let back = |p: &Project| {
        if switched {
            let _ = git(&p.root, &["switch", "--quiet", &here]);
        }
    };
    // Where the main line stands before the merge. The merge commit is
    // amended when a rules file is rendered into it, so the way back
    // is to this commit by name.
    let before = super::git::head(&p.root).map_err(CliError::Other)?;
    let undo = |p: &Project| {
        let _ = git(&p.root, &["merge", "--abort"]);
        let _ = git(&p.root, &["reset", "--quiet", "--hard", &before]);
        back(p);
    };
    let message = format!("chore: close {phase}: {goal}");
    if let Err(e) = git(
        &p.root,
        &["merge", "--quiet", "--no-ff", "-m", &message, &branch],
    ) {
        let _ = git(&p.root, &["merge", "--abort"]);
        back(p);
        return Err(CliError::Other(format!(
            "refused: {branch} conflicts with {main}, which moved during the phase ({})\n  \
             next: merge {main} into {branch}, resolve, merge that as an item, and close again",
            e.lines().next().unwrap_or("merge failed")
        )));
    }
    // A rendered rules file is rendered again into the merge, so a
    // change the phase made to the rules or to the project's part
    // reaches the file the seats read with no step of its own, and the
    // main line never takes a rules file that is not current.
    let rendered = match render_rules_into_merge(&p.root) {
        Ok(rendered) => rendered,
        Err(e) => {
            undo(p);
            return Err(CliError::Other(format!(
                "refused: the rules file could not be rendered into the closing merge ({e}); \
                 the merge was undone and the phase stays open"
            )));
        }
    };
    let failed = failing_checks(p)?;
    if !failed.is_empty() {
        undo(p);
        return Err(CliError::Other(format!(
            "refused: {branch} merged into {main} fails {}; the merge was undone and the phase stays open\n  \
             next: `ris check` after merging {main} into {branch} shows the failure",
            failed.join(", ")
        )));
    }
    let head = super::git::head(&p.root).map_err(CliError::Other)?;
    // A phase branch the harness made is deleted once merged; `-d`
    // refuses if it were somehow not merged.
    let deleted = made && git(&p.root, &["branch", "--quiet", "-d", &branch]).is_ok();
    Ok(merged_line(&branch, &main, &head, deleted, &rendered))
}

/// The branch the closing merge merges into `main`, worked out from
/// where things stand: the phase's branch `named` when the harness
/// `made` it, or else whatever the main checkout is on (`here`). `None`
/// when that is the main line itself, so the phase's work is already
/// there; refused when the main checkout is detached, since there is
/// then no branch to merge into.
fn branch_to_merge(
    main: &str,
    here: &str,
    named: String,
    made: bool,
) -> Result<Option<String>, CliError> {
    let branch = if made { named } else { here.to_owned() };
    if branch == main {
        return Ok(None);
    }
    if here == "HEAD" {
        return Err(detached_main(main));
    }
    Ok(Some(branch))
}

/// What the closing merge says once made: the merge of `branch` into
/// `main` at `head`, that the branch was `deleted`, and each rules file
/// `rendered` into the merge, with its source.
fn merged_line(
    branch: &str,
    main: &str,
    head: &str,
    deleted: bool,
    rendered: &[(String, String)],
) -> String {
    format!(
        "closing merge: {branch} into {main} at {head}; the main worktree is now on {main}{}{}",
        if deleted {
            format!("; {branch} deleted")
        } else {
            String::new()
        },
        rendered
            .iter()
            .map(|(to, source)| format!(
                "\nclosing merge: rendered {to} from the rules and {source}, which the phase changed; the merge carries it"
            ))
            .collect::<String>()
    )
}

/// The full checks on the merged result, in the main worktree, with the
/// variables of the person's checks (`checks::persons_environment`),
/// since the close runs them as the person outside any sandbox: the
/// names of those that fail.
fn failing_checks(p: &Project) -> Result<Vec<String>, CliError> {
    let env = checks::persons_environment(&p.root)?;
    let ran = p
        .checks
        .checks
        .iter()
        .map(|(name, check)| Ok((name, checks::run_check_quietly(&p.root, check, &env)?.0)))
        .collect::<Result<Vec<_>, CliError>>()?;
    Ok(ran
        .into_iter()
        .filter(|(_, passed)| !passed)
        .map(|(name, _)| name.clone())
        .collect())
}

/// Render again each rendered rules file in the merged tree at `root`,
/// and amend the merge commit with those that changed. Returns each
/// file that changed, with its source.
fn render_rules_into_merge(root: &Path) -> Result<Vec<(String, String)>, String> {
    let rendered = ris::rules_file::rerender(root).map_err(|e| e.to_string())?;
    if rendered.is_empty() {
        return Ok(rendered);
    }
    let add: Vec<&str> = ["add", "--"]
        .into_iter()
        .chain(rendered.iter().map(|(to, _)| to.as_str()))
        .collect();
    git(root, &add)?;
    git(root, &["commit", "--quiet", "--amend", "--no-edit"])?;
    Ok(rendered)
}

/// Why the phase's branch cannot take the name `given` (`ris phase open
/// --branch`), or nothing when it can. Nothing is created here, so a
/// refusal leaves the repository as it was.
fn refuse_branch_name(p: &Project, given: &str) -> Result<(), CliError> {
    let main = &p.config.main_line;
    // Asked of git where they are git's: whether this is a repository,
    // whether git takes the name (a name that starts with a dash would
    // be read as an option, here and by whoever uses it), and whether a
    // branch has it already.
    let why = if !p.config.phase_branches {
        Some(BadName::Off)
    } else if !super::git::is_repository(&p.root) {
        Some(BadName::NotGit)
    } else if given.starts_with('-')
        || git(&p.root, &["check-ref-format", "--branch", given]).is_err()
    {
        Some(BadName::Invalid)
    } else if given == main {
        Some(BadName::Main)
    } else if branch_exists(&p.root, given) {
        Some(BadName::Exists)
    } else {
        None
    };
    match why {
        Some(why) => Err(CliError::Other(bad_name_said(given, main, why))),
        None => Ok(()),
    }
}

/// Why a phase's branch cannot take a name.
#[derive(Clone, Copy, Debug)]
enum BadName {
    /// Phase branches are off in the configuration.
    Off,
    /// The project is not a git repository.
    NotGit,
    /// Git does not take it as a branch's name.
    Invalid,
    /// It is the main line's.
    Main,
    /// A branch has it already.
    Exists,
}

/// The refusal of `--branch given` for `why`, with what to do instead;
/// `main` is the main line.
fn bad_name_said(given: &str, main: &str, why: BadName) -> String {
    let (why, next) = match why {
        BadName::Off => (
            "phase branches are off (phase_branches = false), so the phase has no branch to name"
                .to_owned(),
            "open the phase without --branch, or set phase_branches = true in .osiris/config.toml",
        ),
        BadName::NotGit => (
            "the project is not a git repository, so the phase has no branch to name".to_owned(),
            "open the phase without --branch",
        ),
        BadName::Invalid => (
            format!("`{given}` is not a valid branch name"),
            "give a name git takes, such as feature/the-work (`git check-ref-format --branch <name>` says)",
        ),
        BadName::Main => (
            format!(
                "`{given}` is the main line, which the phase's branch is made from and merged into"
            ),
            "give the phase's branch a name of its own",
        ),
        BadName::Exists => (
            format!(
                "the branch `{given}` already exists, and a phase's branch is made new from {main}"
            ),
            "give a name no branch has, or delete that branch first",
        ),
    };
    format!("refused: {why}\n  next: {next}")
}

/// With phase branches on, create the phase's branch from the main
/// line: under the name `given`, or as `phase/P-n`. It is
/// checked out nowhere: seats work in their own worktrees and merges move
/// it by a ref update (D-43), and the main checkout stays where it is. Returns the branch, or `None` when
/// branches are off or the project is not a git repository.
fn open_phase_branch(
    p: &Project,
    phase: PhaseId,
    given: Option<&str>,
) -> Result<Option<String>, CliError> {
    if !p.config.phase_branches || !super::git::is_repository(&p.root) {
        return Ok(None);
    }
    let main = &p.config.main_line;
    let name = match given {
        Some(name) => name.to_owned(),
        None => ris::project::default_phase_branch(phase),
    };
    if !branch_exists(&p.root, main) {
        return Err(CliError::Other(format!(
            "the main line `{main}` has no commits yet, so there is nothing to branch from\n  \
             next: commit on {main} first, set main_line in .osiris/config.toml, \
             or set phase_branches = false"
        )));
    }
    git(&p.root, &["branch", &name, main])
        .map_err(|e| CliError::Other(format!("could not create {name} from {main}: {e}")))?;
    Ok(Some(name))
}

#[cfg(test)]
#[path = "tests/phase.rs"]
mod tests;

fn already_on_main(main: &str) -> String {
    format!("closing merge: none needed; the phase's work is already on {main}")
}

fn detached_main(main: &str) -> CliError {
    CliError::Other(format!(
        "the main worktree is detached; check out {main} there"
    ))
}
