//! Evidence blobs: content-addressed files under `.osiris/evidence/`.
//!
//! Test output, benchmark files and attached logs live here, named by
//! the SHA-256 of their content. The log holds only the hash, so an
//! export of state carries no blob and a blob can be deleted without
//! touching the chain. Writing is idempotent: the same content is the
//! same file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ris_core::ids::{EvidenceId, Hash};
use sha2::{Digest, Sha256};

/// The fewest hex digits of a hash that name evidence by its start.
pub const SHORTEST_START: usize = 8;

/// The hex by which `id`, as `ris show` and the window take an id, names
/// evidence: `E-<hex>` or `E<hex>`, in either case, where the hex is the
/// whole hash or its start of at least [`SHORTEST_START`] digits; given
/// in lower case, as the store names its blobs. None for an id that
/// names no evidence so.
pub fn named_start(id: &str) -> Option<String> {
    id.strip_prefix(['E', 'e'])
        .map(|r| r.strip_prefix('-').unwrap_or(r))
        .filter(|h| h.len() >= SHORTEST_START && h.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

/// What the start of a hash finds among some evidence ids.
#[derive(Debug, PartialEq, Eq)]
pub enum Starting {
    /// No id's hash begins with it.
    None,
    /// One id's hash does.
    One(EvidenceId),
    /// More than one id's hash does: this many.
    Many(usize),
}

/// The one of `ids` whose hash begins with the lower-case hex `start`,
/// or how many do where that is not one. Only where exactly one does is
/// an id named.
///
/// What `ids` holds decides what a start names: `ris show` looks among
/// every blob of the store ([`EvidenceStore::find`]), the window among
/// the evidence its views list (`crate::render::record`), since that is
/// all it holds. The Progress view writes a failed run's evidence as
/// `E-` and the first eight digits of its hash (`assets/progress.html`),
/// so a start the view shows can name that run's evidence in the window
/// while `ris show` finds it shared with another blob of the store and
/// names none. The window opens the evidence of the run the view lists,
/// which is the one among those it shows that the start was cut from.
pub fn starting(ids: impl IntoIterator<Item = EvidenceId>, start: &str) -> Starting {
    match ids
        .into_iter()
        .filter(|id| id.0.to_hex().starts_with(start))
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => Starting::None,
        [id] => Starting::One(*id),
        many => Starting::Many(many.len()),
    }
}

/// A directory of blobs.
pub struct EvidenceStore {
    dir: PathBuf,
}

/// What a prefix of an id finds in the store.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// No blob's id begins with it.
    None,
    /// More than one blob's id begins with it: this many.
    Many(usize),
    /// One blob, its content checked against its id.
    One(EvidenceId, Vec<u8>),
    /// One blob, whose content no longer has its id: it was changed
    /// after it was stored.
    Changed(EvidenceId),
}

/// A stored blob as read: whole, or changed since it was stored.
enum Content {
    Whole(Vec<u8>),
    Changed,
}

impl EvidenceStore {
    /// Use `dir`, creating it if needed.
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// The id content would have, without storing it.
    pub fn id_of(bytes: &[u8]) -> EvidenceId {
        EvidenceId(Hash(Sha256::digest(bytes).into()))
    }

    /// Store `bytes`; return their id. Writes to a temporary name and
    /// renames, so a reader never sees a partial blob.
    pub fn put(&self, bytes: &[u8]) -> io::Result<EvidenceId> {
        let id = Self::id_of(bytes);
        let path = self.path_of(id);
        if path.exists() {
            return Ok(id);
        }
        crate::whole::put(&path, bytes)?;
        Ok(id)
    }

    /// Store a file's content.
    pub fn put_file(&self, file: &Path) -> io::Result<EvidenceId> {
        self.put(&fs::read(file)?)
    }

    /// The blob, if it is still here. Content is checked against the id
    /// on the way out.
    pub fn get(&self, id: EvidenceId) -> io::Result<Option<Vec<u8>>> {
        match self.read(id)? {
            None => Ok(None),
            Some(Content::Whole(bytes)) => Ok(Some(bytes)),
            Some(Content::Changed) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("evidence {id} does not match its content"),
            )),
        }
    }

    /// The blob whose id begins with the hex `prefix`, read as `get`
    /// reads it, or what stands in the way of one.
    pub fn find(&self, prefix: &str) -> io::Result<Found> {
        let ids = fs::read_dir(&self.dir)?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|name| Hash::from_hex(&name).map(EvidenceId));
        Ok(match starting(ids, prefix) {
            Starting::None => Found::None,
            Starting::One(id) => match self.read(id)? {
                None => Found::None,
                Some(Content::Whole(bytes)) => Found::One(id, bytes),
                Some(Content::Changed) => Found::Changed(id),
            },
            Starting::Many(n) => Found::Many(n),
        })
    }

    /// The blob's bytes, checked against its id; `None` when it is gone.
    fn read(&self, id: EvidenceId) -> io::Result<Option<Content>> {
        match fs::read(self.path_of(id)) {
            Ok(bytes) if Self::id_of(&bytes) == id => Ok(Some(Content::Whole(bytes))),
            Ok(_) => Ok(Some(Content::Changed)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether the blob is present.
    pub fn has(&self, id: EvidenceId) -> bool {
        self.path_of(id).exists()
    }

    fn path_of(&self, id: EvidenceId) -> PathBuf {
        self.dir.join(id.0.to_hex())
    }
}

#[cfg(test)]
#[path = "tests/evidence.rs"]
mod tests;
