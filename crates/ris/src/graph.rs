//! The graph `ris summary` draws: items, open decisions and open person
//! actions as nodes, and the links between them as edges, drawn as a
//! tree.
//!
//! For the open phase it is the phase's picture: every item of the
//! phase in whatever state, each unmerged item from an earlier phase
//! that one of them waits on (and what that waits on in turn), and the
//! open decisions and person actions attached to any of those, whatever
//! phase raised them. Every node is drawn, linked or not. With `--all`
//! it is the work in motion in every phase: open decisions, open person
//! actions and unmerged items, where a node with no edge is counted,
//! not drawn. In both, a decision sent back to be written again is
//! drawn as an open one is, with its own state: it still holds its item.
//!
//! Edges point from what must happen first to what waits on it or is
//! shaped by it:
//!
//! - a decision to each item it was raised about, and a person action
//!   to each item it blocks or informs: `blocks` when the item is set
//!   aside on it, `informs` otherwise;
//! - an item to each item that depends on it: `blocks` while the
//!   dependency is unmerged (it must merge first), `met` once it has
//!   merged;
//! - a merged item to each item added to correct its work: `reworks`,
//!   which holds nothing back.
//!
//! The links come from the reverse index, and an item stands for the
//! items it replaced. A node with two parents is drawn under the first one reached and shown as
//! `(above)` under the others, so every edge appears exactly once.
//! Lines are cut at [`WIDTH`] columns and the drawing at [`MAX_LINES`].

use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools;
use ris_core::ids::{ActionId, DecisionId, ItemId};
use ris_core::primitives::{ActionState, Blocker, ItemState};

use crate::project::Loaded;
use crate::render::Scope;

/// The widest a drawn line may be, in characters.
pub const WIDTH: usize = 80;
/// The most lines the drawing takes; the rest is counted.
pub const MAX_LINES: usize = 40;

/// A node: decisions, then person actions, then items, each by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Node {
    Decision(DecisionId),
    Action(ActionId),
    Item(ItemId),
}

impl Node {
    /// The node's id as it is written: `D-4`, `A-2`, `I-7`.
    pub fn text(&self) -> String {
        match self {
            Self::Decision(d) => d.to_string(),
            Self::Action(a) => a.to_string(),
            Self::Item(i) => i.to_string(),
        }
    }
}

/// How hard a link is: the target cannot proceed until the source
/// resolves (`Blocks`), proceeds and is shaped by it (`Informs`), or
/// waited on a dependency that has since merged (`Met`). `Reworks`
/// holds nothing back: the target corrects the source's merged work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Blocks,
    Informs,
    Met,
    Reworks,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::Informs => "informs",
            Self::Met => "met",
            Self::Reworks => "reworks",
        }
    }
}

/// A line of the tree: its node, what is drawn before it, and whether
/// the node was drawn in full on a line above, under another parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: Node,
    /// The branches of the lines above it that run past it (`│   ` or
    /// blank), then its own: `├── ` or `└── `, `├╌╌ ` or `└╌╌ ` where
    /// its parent informs it, and `├┈┈ ` or `└┈┈ ` where it reworks its
    /// parent. Empty for a root.
    pub branch: String,
    pub above: bool,
}

/// The nodes and the edges between them.
pub struct Graph {
    /// Every node, linked or not.
    pub nodes: BTreeSet<Node>,
    /// `from → [(to, kind)]`, children in order.
    pub edges: BTreeMap<Node, Vec<(Node, Kind)>>,
    /// The open phase's picture: a node with no edge is drawn and
    /// listed, where the graph of every phase only counts it.
    pub whole: bool,
}

impl Graph {
    pub fn of(l: &Loaded) -> Self {
        Self::of_scope(l, Scope::All)
    }

    /// The graph for `scope`: the open phase's picture, or the work in
    /// motion in every phase.
    pub fn of_scope(l: &Loaded, scope: Scope) -> Self {
        let s = &l.state;
        let whole = scope != Scope::All;
        let nodes: BTreeSet<Node> = if whole {
            phase_nodes(l, scope)
        } else {
            let decisions = s.pending_decisions().map(|d| Node::Decision(d.id));
            let actions = s
                .actions
                .values()
                .filter(|a| a.state == ActionState::Open)
                .map(|a| Node::Action(a.id));
            let items = s
                .items
                .values()
                .filter(|i| {
                    !matches!(
                        i.state,
                        ItemState::Merged { .. }
                            | ItemState::Superseded { .. }
                            | ItemState::Retired { .. }
                    )
                })
                .map(|i| Node::Item(i.id));
            decisions.chain(actions).chain(items).collect()
        };
        Self::linking(l, nodes, whole)
    }

    /// The graph of `items` alone, each of them shown, linked or not:
    /// the tree `ris summary` draws, of those items and the links among
    /// them only.
    pub fn of_items(l: &Loaded, items: impl IntoIterator<Item = ItemId>) -> Self {
        Self::linking(l, items.into_iter().map(Node::Item).collect(), true)
    }

    /// `nodes` with the links among them; `whole` as [`Graph::whole`].
    fn linking(l: &Loaded, nodes: BTreeSet<Node>, whole: bool) -> Self {
        let edges = nodes
            .iter()
            .filter_map(|n| match n {
                Node::Item(item) => Some(*item),
                _ => None,
            })
            .flat_map(|item| {
                links_to(l, &nodes, item)
                    .into_iter()
                    .map(move |(from, kind)| (from, (Node::Item(item), kind)))
            })
            .into_group_map()
            .into_iter()
            .map(|(from, children)| (from, children.into_iter().sorted().dedup().collect()))
            .collect();
        Self {
            nodes,
            edges,
            whole,
        }
    }

    /// The nodes that are drawn and listed: every one in the phase's
    /// picture, otherwise those with an edge.
    fn shown(&self) -> BTreeSet<Node> {
        if self.whole {
            self.nodes.clone()
        } else {
            self.linked()
        }
    }

    /// The nodes an edge leads to: those with a parent.
    fn children(&self) -> impl Iterator<Item = Node> {
        self.edges.values().flatten().map(|(child, _)| *child)
    }

    fn linked(&self) -> BTreeSet<Node> {
        self.edges.keys().copied().chain(self.children()).collect()
    }

    /// The tree as lines, with what was left out counted.
    pub fn draw(&self, l: &Loaded) -> String {
        let linked = self.linked();
        if self.whole && self.nodes.is_empty() {
            return "no items in this phase yet\n  next: `ris item add \"...\"`".into();
        }
        if !self.whole && linked.is_empty() {
            return "no links between open decisions and unmerged items".into();
        }
        let lines = self.lines(&|n| label(l, n));
        let more = (lines.len() > MAX_LINES).then(|| {
            format!(
                "and {} more line(s): ris --json summary has the whole graph",
                lines.len() - MAX_LINES
            )
        });
        let unlinked = self.nodes.len() - linked.len();
        let loose = (!self.whole && unlinked > 0)
            .then(|| format!("{unlinked} open decision(s) and unmerged item(s) have no links"));
        lines
            .iter()
            .take(MAX_LINES)
            .cloned()
            .chain(more)
            .chain(loose)
            .join("\n")
    }

    /// Every drawn line, uncut in number, each node labelled by `label`
    /// and one drawn above named only.
    fn lines(&self, label: &dyn Fn(Node) -> String) -> Vec<String> {
        self.rows()
            .iter()
            .map(|r| {
                let text = if r.above {
                    format!("{}  (above)", r.node.text())
                } else {
                    label(r.node)
                };
                cut(&format!("{}{text}", r.branch), WIDTH)
            })
            .collect()
    }

    /// The tree's lines in the order they are drawn. Roots (shown nodes
    /// with no parent) are walked first; then any shown node the walk
    /// missed is walked as a root. Only a cycle has no root, and the log
    /// can hold one written before supersede refused them; without this
    /// second pass its nodes and edges would vanish from the drawing.
    pub fn rows(&self) -> Vec<Row> {
        let linked = self.shown();
        let has_parent: BTreeSet<Node> = self.children().collect();
        // The rows so far and the nodes drawn in them, with `node` walked
        // as a root where no row has drawn it yet.
        let walked = |(rows, drawn): (Vec<Row>, BTreeSet<Node>), node: &Node| {
            if drawn.contains(node) {
                return (rows, drawn);
            }
            let (below, drawn) = self.walk(*node, None, "", true, &drawn);
            (rows.into_iter().chain(below).collect(), drawn)
        };
        let roots = linked.iter().filter(|n| !has_parent.contains(n));
        let from_roots = roots.fold((Vec::new(), BTreeSet::new()), walked);
        linked.iter().fold(from_roots, walked).0
    }

    /// The row of `node` and the rows of what hangs below it, with the
    /// nodes drawn once it is walked: `drawn` holds those drawn before
    /// it.
    fn walk(
        &self,
        node: Node,
        via: Option<Kind>,
        prefix: &str,
        last: bool,
        drawn: &BTreeSet<Node>,
    ) -> (Vec<Row>, BTreeSet<Node>) {
        let (branch, carry) = match (via, last) {
            (None, _) => ("", ""),
            (Some(Kind::Blocks | Kind::Met), false) => ("├── ", "│   "),
            (Some(Kind::Blocks | Kind::Met), true) => ("└── ", "    "),
            (Some(Kind::Informs), false) => ("├╌╌ ", "│   "),
            (Some(Kind::Informs), true) => ("└╌╌ ", "    "),
            (Some(Kind::Reworks), false) => ("├┈┈ ", "│   "),
            (Some(Kind::Reworks), true) => ("└┈┈ ", "    "),
        };
        let above = drawn.contains(&node);
        let row = Row {
            node,
            branch: format!("{prefix}{branch}"),
            above,
        };
        if above {
            return (vec![row], drawn.clone());
        }
        let drawn: BTreeSet<Node> = drawn.iter().copied().chain([node]).collect();
        let children = self.edges.get(&node).cloned().unwrap_or_default();
        let next = format!("{prefix}{carry}");
        children
            .iter()
            .enumerate()
            .fold((vec![row], drawn), |(rows, drawn), (k, (child, kind))| {
                let last = k + 1 == children.len();
                let (below, drawn) = self.walk(*child, Some(*kind), &next, last, &drawn);
                (rows.into_iter().chain(below).collect(), drawn)
            })
    }

    /// Nodes and edges for `--json`.
    pub fn json(&self, l: &Loaded) -> crate::schema::Graph {
        let nodes = self
            .shown()
            .iter()
            .map(|n| crate::schema::GraphNode {
                id: n.text(),
                state: state(l, *n),
                phase: match n {
                    Node::Item(i) => l.state.items[i].phase,
                    _ => None,
                },
            })
            .collect();
        let edges = self
            .edges
            .iter()
            .flat_map(|(from, children)| {
                children
                    .iter()
                    .map(move |(to, kind)| crate::schema::GraphEdge {
                        from: from.text(),
                        to: to.text(),
                        kind: kind.word(),
                    })
            })
            .collect();
        crate::schema::Graph {
            nodes,
            edges,
            unlinked: self.nodes.len() - self.linked().len(),
        }
    }
}

fn state(l: &Loaded, n: Node) -> &'static str {
    match n {
        Node::Decision(d) => l.state.decisions[&d].state.name(),
        Node::Action(a) => match l.state.actions[&a].state {
            ActionState::Open => "for you",
            ActionState::Done { .. } => "done",
        },
        Node::Item(i) => crate::render::shown_state(l, &l.state.items[&i]),
    }
}

/// The nodes of the open phase's picture: its items, what they wait on
/// from earlier phases, and the open decisions and person actions
/// attached to any of those. Nothing, with no phase open.
fn phase_nodes(l: &Loaded, scope: Scope) -> BTreeSet<Node> {
    let s = &l.state;
    let own: BTreeSet<ItemId> = s
        .items
        .values()
        .filter(|i| {
            scope.item(i)
                && !matches!(
                    i.state,
                    ItemState::Superseded { .. } | ItemState::Retired { .. }
                )
        })
        .map(|i| i.id)
        .collect();
    // The phase's items and what they wait on, step by step: each step
    // holds the items it newly reached and every item reached so far,
    // and the last holds them all.
    let waited_on = |reached: &BTreeSet<ItemId>, seen: &BTreeSet<ItemId>| -> BTreeSet<ItemId> {
        reached
            .iter()
            .flat_map(|item| s.unlanded_dependencies(&s.items[item]))
            .filter(|dep| s.items.contains_key(dep) && !seen.contains(dep))
            .collect()
    };
    let items = std::iter::successors(Some((own.clone(), own)), |(reached, seen)| {
        let next = waited_on(reached, seen);
        let seen = seen.union(&next).copied().collect();
        (!next.is_empty()).then_some((next, seen))
    })
    .last()
    .map(|(_, seen)| seen)
    .unwrap_or_default();
    let sources = || items.iter().flat_map(|item| s.lineage(*item));
    let decisions = sources()
        .flat_map(|source| s.decisions_about(source).iter().copied().collect_vec())
        .filter(|d| s.decisions[d].state.is_pending())
        .map(Node::Decision);
    let actions = sources()
        .flat_map(|source| s.actions_about(source).iter().copied().collect_vec())
        .filter(|a| s.actions[a].state == ActionState::Open)
        .map(Node::Action);
    items
        .iter()
        .copied()
        .map(Node::Item)
        .chain(decisions)
        .chain(actions)
        .collect()
}

/// What links to `item` from among `nodes`, each with how hard the link
/// is: the person actions and the decisions about it or about what it
/// replaced, the items it depends on, and the item it reworks.
fn links_to(l: &Loaded, nodes: &BTreeSet<Node>, item: ItemId) -> Vec<(Node, Kind)> {
    let s = &l.state;
    let held = |blocker: Blocker| {
        let blocked = matches!(
            &s.items[&item].state,
            ItemState::Blocked { on } if on.contains(&blocker)
        );
        if blocked { Kind::Blocks } else { Kind::Informs }
    };
    // What this item stands for: itself and what it replaced.
    let about = s.lineage(item).into_iter().flat_map(|source| {
        let actions = s
            .actions_about(source)
            .iter()
            .map(|a| (Node::Action(*a), held(Blocker::Action(*a))));
        let decisions = s
            .decisions_about(source)
            .iter()
            .map(|d| (Node::Decision(*d), held(Blocker::Decision(*d))));
        actions.chain(decisions).collect_vec()
    });
    let depended_on = s.items[&item]
        .depends_on
        .iter()
        .map(|dep| s.current(*dep))
        .filter(|dep| nodes.contains(&Node::Item(*dep)))
        .map(|dep| {
            let kind = match s.items[&dep].state {
                ItemState::Merged { .. } => Kind::Met,
                _ => Kind::Blocks,
            };
            (Node::Item(dep), kind)
        });
    let reworked = s.items[&item]
        .reworks
        .map(|reworked| (Node::Item(s.current(reworked)), Kind::Reworks));
    about
        .chain(depended_on)
        .chain(reworked)
        .filter(|(from, _)| nodes.contains(from))
        .collect()
}

/// A node's line: id, state, who holds a claimed item, the phase of an
/// item that is not the open phase's, and its text.
fn label(l: &Loaded, n: Node) -> String {
    let text = match n {
        Node::Decision(d) => l.text(l.state.decisions[&d].worded, "question"),
        Node::Action(a) => l.text(l.state.actions[&a].at, "what"),
        Node::Item(i) => l.text(l.state.items[&i].at, "goal"),
    };
    let note = match n {
        Node::Item(i) => item_note(l, &l.state.items[&i]),
        _ => String::new(),
    };
    format!("{}  {}{note}  {text}", n.text(), state(l, n))
}

/// What an item's line says after its state: who holds it, where it is
/// claimed, and its phase, where that is not the open one.
fn item_note(l: &Loaded, item: &ris_core::primitives::Item) -> String {
    let holder = match &item.state {
        ItemState::Claimed { agent } => format!(" ({agent})"),
        _ => String::new(),
    };
    let elsewhere = l
        .state
        .open_phase()
        .is_some_and(|p| Some(p.id) != item.phase);
    let phase = match item.phase {
        _ if !elsewhere => String::new(),
        Some(phase) => format!(" [{phase}]"),
        None => " [no phase]".to_owned(),
    };
    format!("{holder}{phase}")
}

/// At most `width` characters, ending in `…` when cut.
pub(crate) fn cut(s: &str, width: usize) -> String {
    if s.chars().count() <= width {
        return s.to_owned();
    }
    let kept: String = s.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}…")
}

#[cfg(test)]
#[path = "tests/graph.rs"]
mod tests;
