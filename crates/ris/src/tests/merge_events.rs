//! Merge records used by the queue and seat wake tests.

use ris_core::event::Structure;
use ris_core::ids::{CommitHash, ItemId};
use ris_core::primitives::MergeReason;

pub(crate) fn left(item: u32) -> Structure {
    Structure::MergeLeft { item: ItemId(item) }
}

pub(crate) fn refused(item: u32) -> Structure {
    Structure::MergeRefused {
        item: ItemId(item),
        reason: MergeReason::Check,
    }
}

pub(crate) fn merged(item: u32) -> Structure {
    Structure::ItemMerged {
        item: ItemId(item),
        commit: CommitHash("abc".into()),
        lines_added: None,
        lines_removed: None,
    }
}
