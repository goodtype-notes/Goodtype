//! Transaction recovery with compact binary ink and legacy JSON compatibility.

use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{Page, ink_codec, layout};

use super::{
    MAX_RECOVERY_BYTES, NotebookSnapshot, RECOVERY_CANDIDATE_LIMIT, StorageError, files::*,
    history::*, invalid, invalid_error, paths::*, validate::*, write::*,
};

const MAGIC: &[u8; 8] = b"GTREC\0\r\n";
const FORMAT_VERSION: u32 = 2;
/// Version 2 plus a table of ink blobs that both snapshots reference by index, so a layer the
/// transaction leaves byte-identical is stored once. Written only when a blob is shared; a reader
/// that knows only version 2 refuses it and leaves the notebook closed.
const SHARED_INK_VERSION: u32 = 3;
const HEADER_BYTES: usize = 16;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BinaryMetadata {
    previous: StoredSnapshot,
    candidate: StoredSnapshot,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredSnapshot {
    snapshot: NotebookSnapshot,
    ink_layer_lengths: Vec<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SharedMetadata {
    previous: SharedSnapshot,
    candidate: SharedSnapshot,
    /// Byte length of each blob, in payload order.
    ink_blob_lengths: Vec<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SharedSnapshot {
    snapshot: NotebookSnapshot,
    /// The blob holding each `page.inkLayers` entry, in order.
    ink_layer_blobs: Vec<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LegacyIntent {
    version: u32,
    previous: NotebookSnapshot,
    candidate: NotebookSnapshot,
}

#[derive(Clone, Copy)]
enum IntentFormat {
    Binary,
    Legacy,
}

struct RecoveryIntent {
    previous: NotebookSnapshot,
    candidate: NotebookSnapshot,
    /// The exact codec bytes of each side's ink layers; a legacy JSON intent has none.
    ink: Option<[Vec<Vec<u8>>; 2]>,
}

/// Record both states before a transactional write touches canonical files. `previous_ink` and
/// `candidate_ink` are the codec bytes of each snapshot's `ink_layers`, in order: bytes the caller
/// encoded, or loaded bytes it decoded the layer from. `shared[j]`, when set, names the previous
/// layer whose bytes candidate layer `j` is, so the intent stores them once.
pub(crate) fn stage_transaction(
    root: &Path,
    previous: &NotebookSnapshot,
    previous_ink: &[&[u8]],
    candidate: &NotebookSnapshot,
    candidate_ink: &[&[u8]],
    shared: &[Option<usize>],
) -> Result<(), StorageError> {
    if root.join(layout::PENDING_TRANSACTION).exists()
        || root.join(layout::LEGACY_PENDING_TRANSACTION).exists()
    {
        return invalid("a pending recovery transaction already exists");
    }
    let bytes = encode_intent(previous, previous_ink, candidate, candidate_ink, shared)?;
    write_atomic(root, layout::PENDING_TRANSACTION, &bytes)
}

fn encode_intent(
    previous: &NotebookSnapshot,
    previous_ink: &[&[u8]],
    candidate: &NotebookSnapshot,
    candidate_ink: &[&[u8]],
    shared: &[Option<usize>],
) -> Result<Vec<u8>, StorageError> {
    // The budget counts every snapshot's ink in full, shared or not, so sharing can never let an
    // intent describe more than the unshared format could.
    let mut payload_bytes = 0usize;
    let previous_stored = store_snapshot(previous, previous_ink, &mut payload_bytes)?;
    let candidate_stored = store_snapshot(candidate, candidate_ink, &mut payload_bytes)?;
    if shared.len() != candidate_ink.len() {
        return invalid("recovery staging needs a sharing decision for every candidate layer");
    }
    if shared.iter().any(Option::is_some) {
        return encode_shared(
            previous_stored.snapshot,
            previous_ink,
            candidate_stored.snapshot,
            candidate_ink,
            shared,
        );
    }
    let metadata = serde_json::to_vec(&BinaryMetadata {
        previous: previous_stored,
        candidate: candidate_stored,
    })?;
    let metadata_len = u32::try_from(metadata.len())
        .map_err(|_| invalid_error("recovery metadata length exceeds u32"))?;
    let total_len = HEADER_BYTES
        .checked_add(metadata.len())
        .and_then(|value| value.checked_add(payload_bytes))
        .ok_or_else(|| invalid_error("recovery data length overflow"))?;
    if total_len > MAX_RECOVERY_BYTES {
        return Err(StorageError::InvalidNotebook(format!(
            "recovery data is {total_len} bytes; maximum is {MAX_RECOVERY_BYTES}"
        )));
    }

    let mut bytes = Vec::with_capacity(total_len);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&metadata_len.to_le_bytes());
    bytes.extend_from_slice(&metadata);
    for layer in previous_ink.iter().chain(candidate_ink) {
        bytes.extend_from_slice(layer);
    }
    debug_assert_eq!(bytes.len(), total_len);
    Ok(bytes)
}

/// The version-3 envelope: every previous layer is a blob, and a candidate layer is either one
/// of those, proven byte-identical, or a blob of its own.
fn encode_shared(
    previous: NotebookSnapshot,
    previous_ink: &[&[u8]],
    candidate: NotebookSnapshot,
    candidate_ink: &[&[u8]],
    shared: &[Option<usize>],
) -> Result<Vec<u8>, StorageError> {
    let mut blobs = previous_ink.to_vec();
    let mut candidate_blobs = Vec::with_capacity(candidate_ink.len());
    let mut used = vec![false; previous_ink.len()];
    for (bytes, shared) in candidate_ink.iter().zip(shared) {
        let index = match *shared {
            Some(index) => {
                if previous_ink.get(index) != Some(bytes)
                    || std::mem::replace(&mut used[index], true)
                {
                    return invalid("a shared recovery ink layer is not one identical blob");
                }
                index
            }
            None => {
                blobs.push(bytes);
                blobs.len() - 1
            }
        };
        candidate_blobs.push(blob_index(index)?);
    }
    let metadata = serde_json::to_vec(&SharedMetadata {
        previous: SharedSnapshot {
            snapshot: previous,
            ink_layer_blobs: (0..previous_ink.len())
                .map(blob_index)
                .collect::<Result<_, _>>()?,
        },
        candidate: SharedSnapshot {
            snapshot: candidate,
            ink_layer_blobs: candidate_blobs,
        },
        ink_blob_lengths: blobs
            .iter()
            .map(|blob| {
                u32::try_from(blob.len())
                    .map_err(|_| invalid_error("recovery ink layer length exceeds u32"))
            })
            .collect::<Result<_, _>>()?,
    })?;
    let metadata_len = u32::try_from(metadata.len())
        .map_err(|_| invalid_error("recovery metadata length exceeds u32"))?;
    let total_len = blobs
        .iter()
        .try_fold(HEADER_BYTES + metadata.len(), |total, blob| {
            total.checked_add(blob.len())
        })
        .filter(|total| *total <= MAX_RECOVERY_BYTES)
        .ok_or_else(|| invalid_error("recovery data exceeds its maximum"))?;
    let mut bytes = Vec::with_capacity(total_len);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&SHARED_INK_VERSION.to_le_bytes());
    bytes.extend_from_slice(&metadata_len.to_le_bytes());
    bytes.extend_from_slice(&metadata);
    for blob in blobs {
        bytes.extend_from_slice(blob);
    }
    debug_assert_eq!(bytes.len(), total_len);
    Ok(bytes)
}

fn blob_index(index: usize) -> Result<u32, StorageError> {
    u32::try_from(index).map_err(|_| invalid_error("recovery ink blob index exceeds u32"))
}

/// Decode a version-3 envelope. Every index, length and the aggregate expanded size are checked
/// before the codec allocates anything, each blob is decoded once, and the layer it holds must be
/// the one the referencing page names at that position.
fn decode_shared(bytes: &[u8], metadata_end: usize) -> Result<RecoveryIntent, StorageError> {
    let metadata: SharedMetadata = serde_json::from_slice(&bytes[HEADER_BYTES..metadata_end])?;
    let lengths = metadata
        .ink_blob_lengths
        .iter()
        .map(|length| {
            usize::try_from(*length)
                .ok()
                .filter(|length| *length <= super::MAX_INK_BYTES)
                .ok_or_else(|| invalid_error("recovery ink blob length is unsupported"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut offsets = Vec::with_capacity(lengths.len());
    let end = lengths.iter().try_fold(metadata_end, |offset, length| {
        offsets.push(offset);
        offset
            .checked_add(*length)
            .ok_or_else(|| invalid_error("recovery ink blob offset overflow"))
    })?;
    if end != bytes.len() {
        return Err(StorageError::InvalidNotebook(format!(
            "recovery data is {} bytes; metadata requires {end}",
            bytes.len()
        )));
    }
    let mut referenced = vec![false; lengths.len()];
    let mut expanded = 0usize;
    for side in [&metadata.previous, &metadata.candidate] {
        if !side.snapshot.ink_layers.is_empty() || !side.snapshot.assets.is_empty() {
            return invalid("recovery metadata must not embed ink layers or asset bytes");
        }
        if side.ink_layer_blobs.len() != side.snapshot.page.ink_layers.len() {
            return invalid("recovery ink blobs do not match page references");
        }
        let mut seen = vec![false; lengths.len()];
        for blob in &side.ink_layer_blobs {
            let index = usize::try_from(*blob)
                .ok()
                .filter(|index| *index < lengths.len())
                .ok_or_else(|| invalid_error("recovery ink blob reference is out of range"))?;
            if std::mem::replace(&mut seen[index], true) {
                return invalid("one snapshot references a recovery ink blob twice");
            }
            referenced[index] = true;
            expanded = expanded
                .checked_add(lengths[index])
                .filter(|total| *total <= MAX_RECOVERY_BYTES)
                .ok_or_else(|| invalid_error("recovery ink expands beyond its maximum"))?;
        }
    }
    if referenced.contains(&false) {
        return invalid("recovery data holds an unreferenced ink blob");
    }
    let mut decoded: Vec<Option<crate::InkLayer>> = vec![None; lengths.len()];
    let mut sides = Vec::with_capacity(2);
    for side in [metadata.previous, metadata.candidate] {
        let mut snapshot = side.snapshot;
        let mut payloads = Vec::with_capacity(side.ink_layer_blobs.len());
        // Blobs follow the snapshot's layer order, which need not match the page's reference
        // order, so each layer is matched to its reference by id.
        let mut layer_ids = std::collections::HashSet::new();
        for blob in side.ink_layer_blobs {
            let index = blob as usize;
            let blob_bytes = &bytes[offsets[index]..offsets[index] + lengths[index]];
            let layer = match &decoded[index] {
                Some(layer) => layer.clone(),
                None => ink_codec::decode(blob_bytes)?,
            };
            if layer.page_id != snapshot.page.id
                || !snapshot
                    .page
                    .ink_layers
                    .iter()
                    .any(|reference| reference.id == layer.id)
                || !layer_ids.insert(layer.id.clone())
            {
                return invalid("a recovery ink blob belongs to another layer or page");
            }
            decoded[index].get_or_insert_with(|| layer.clone());
            snapshot.ink_layers.push(layer);
            payloads.push(blob_bytes.to_vec());
        }
        sides.push((snapshot, payloads));
    }
    let (candidate, candidate_ink) = sides.pop().expect("two sides");
    let (previous, previous_ink) = sides.pop().expect("two sides");
    Ok(RecoveryIntent {
        previous,
        candidate,
        ink: Some([previous_ink, candidate_ink]),
    })
}

fn store_snapshot(
    snapshot: &NotebookSnapshot,
    ink: &[&[u8]],
    payload_bytes: &mut usize,
) -> Result<StoredSnapshot, StorageError> {
    if ink.len() != snapshot.ink_layers.len() {
        return invalid("recovery staging needs the bytes of every ink layer");
    }
    let metadata_snapshot = NotebookSnapshot {
        calculations: snapshot.calculations.clone(),
        manifest: snapshot.manifest.clone(),
        page: snapshot.page.clone(),
        blocks: snapshot.blocks.clone(),
        assets: Vec::new(),
        ink_layers: Vec::new(),
    };
    let mut lengths = Vec::with_capacity(ink.len());
    for layer in ink {
        let next_payload = payload_bytes
            .checked_add(layer.len())
            .ok_or_else(|| invalid_error("recovery payload length overflow"))?;
        if next_payload > MAX_RECOVERY_BYTES {
            return Err(StorageError::InvalidNotebook(format!(
                "recovery ink payload is {next_payload} bytes; maximum is {MAX_RECOVERY_BYTES}"
            )));
        }
        *payload_bytes = next_payload;
        lengths.push(
            u32::try_from(layer.len())
                .map_err(|_| invalid_error("recovery ink layer length exceeds u32"))?,
        );
    }
    Ok(StoredSnapshot {
        snapshot: metadata_snapshot,
        ink_layer_lengths: lengths,
    })
}

/// Stage with every layer encoded, as a writer that loaded nothing would.
#[cfg(test)]
pub(crate) fn stage_encoded(
    root: &Path,
    previous: &NotebookSnapshot,
    candidate: &NotebookSnapshot,
) -> Result<(), StorageError> {
    let (previous_ink, candidate_ink) = (encode_layers(previous), encode_layers(candidate));
    stage_transaction(
        root,
        previous,
        &previous_ink.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        candidate,
        &candidate_ink.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        &vec![None; candidate_ink.len()],
    )
}

#[cfg(test)]
fn encode_layers(snapshot: &NotebookSnapshot) -> Vec<Vec<u8>> {
    snapshot
        .ink_layers
        .iter()
        .map(|layer| ink_codec::encode(layer).unwrap())
        .collect()
}

fn decode_binary(bytes: &[u8]) -> Result<RecoveryIntent, StorageError> {
    if bytes.len() > MAX_RECOVERY_BYTES {
        return Err(StorageError::InvalidNotebook(format!(
            "recovery data is {} bytes; maximum is {MAX_RECOVERY_BYTES}",
            bytes.len()
        )));
    }
    if bytes.len() < HEADER_BYTES {
        return invalid("recovery header is truncated");
    }
    if &bytes[..MAGIC.len()] != MAGIC {
        return invalid("recovery magic is invalid");
    }
    let version = read_u32(bytes, 8)?;
    if version != FORMAT_VERSION && version != SHARED_INK_VERSION {
        return Err(StorageError::InvalidNotebook(format!(
            "unsupported recovery format version {version}"
        )));
    }
    let metadata_len = usize::try_from(read_u32(bytes, 12)?)
        .map_err(|_| invalid_error("recovery metadata length is unsupported"))?;
    let metadata_end = HEADER_BYTES
        .checked_add(metadata_len)
        .ok_or_else(|| invalid_error("recovery metadata offset overflow"))?;
    let metadata_slice = bytes
        .get(HEADER_BYTES..metadata_end)
        .ok_or_else(|| invalid_error("recovery metadata is truncated"))?;
    if version == SHARED_INK_VERSION {
        return decode_shared(bytes, metadata_end);
    }
    let metadata: BinaryMetadata = serde_json::from_slice(metadata_slice)?;

    // Prove every declared blob fits and the envelope has no trailing bytes before the codec
    // allocates any point arrays.
    let expected_end = metadata
        .previous
        .ink_layer_lengths
        .iter()
        .chain(&metadata.candidate.ink_layer_lengths)
        .try_fold(metadata_end, |offset, length| {
            let length = usize::try_from(*length)
                .map_err(|_| invalid_error("recovery ink layer length is unsupported"))?;
            offset
                .checked_add(length)
                .ok_or_else(|| invalid_error("recovery ink layer offset overflow"))
        })?;
    if expected_end != bytes.len() {
        return Err(StorageError::InvalidNotebook(format!(
            "recovery data is {} bytes; metadata requires {expected_end}",
            bytes.len()
        )));
    }

    let mut offset = metadata_end;
    let (previous, previous_ink) = load_snapshot(metadata.previous, bytes, &mut offset)?;
    let (candidate, candidate_ink) = load_snapshot(metadata.candidate, bytes, &mut offset)?;
    debug_assert_eq!(offset, bytes.len());
    Ok(RecoveryIntent {
        previous,
        candidate,
        ink: Some([previous_ink, candidate_ink]),
    })
}

fn load_snapshot(
    mut stored: StoredSnapshot,
    bytes: &[u8],
    offset: &mut usize,
) -> Result<(NotebookSnapshot, Vec<Vec<u8>>), StorageError> {
    if !stored.snapshot.ink_layers.is_empty() || !stored.snapshot.assets.is_empty() {
        return invalid("recovery metadata must not embed ink layers or asset bytes");
    }
    if stored.ink_layer_lengths.len() != stored.snapshot.page.ink_layers.len() {
        return invalid("recovery ink layer lengths do not match page references");
    }
    let mut layers = Vec::with_capacity(stored.ink_layer_lengths.len());
    let mut payloads = Vec::with_capacity(stored.ink_layer_lengths.len());
    for length in stored.ink_layer_lengths {
        let length = usize::try_from(length)
            .map_err(|_| invalid_error("recovery ink layer length is unsupported"))?;
        let end = offset
            .checked_add(length)
            .ok_or_else(|| invalid_error("recovery ink layer offset overflow"))?;
        let encoded = bytes
            .get(*offset..end)
            .ok_or_else(|| invalid_error("recovery ink layer is truncated"))?;
        layers.push(ink_codec::decode(encoded)?);
        payloads.push(encoded.to_vec());
        *offset = end;
    }
    stored.snapshot.ink_layers = layers;
    Ok((stored.snapshot, payloads))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, StorageError> {
    let raw = bytes
        .get(offset..offset + size_of::<u32>())
        .ok_or_else(|| invalid_error("recovery header is truncated"))?;
    Ok(u32::from_le_bytes(raw.try_into().map_err(|_| {
        invalid_error("recovery header field width is invalid")
    })?))
}

fn decode_legacy(bytes: &[u8]) -> Result<RecoveryIntent, StorageError> {
    let intent: LegacyIntent = serde_json::from_slice(bytes)?;
    if intent.version != 1 {
        return invalid("unsupported legacy recovery intent version");
    }
    Ok(RecoveryIntent {
        previous: intent.previous,
        candidate: intent.candidate,
        ink: None,
    })
}

fn validate_intent(intent: &RecoveryIntent) -> Result<(), StorageError> {
    validate_snapshot_versions(&intent.previous)?;
    validate_snapshot_versions(&intent.candidate)?;
    if intent.previous.manifest.id != intent.candidate.manifest.id
        || intent.previous.page.id != intent.candidate.page.id
        || page_reference(&intent.previous.manifest, &intent.previous.page.id)?.path
            != page_reference(&intent.candidate.manifest, &intent.candidate.page.id)?.path
    {
        return invalid("recovery states must describe the same notebook and page path");
    }
    let expected_revision = intent
        .previous
        .page
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid_error("recovery revision overflow"))?;
    if intent.candidate.page.revision != expected_revision {
        return invalid("recovery revisions are not consecutive");
    }
    Ok(())
}

fn read_intent(
    root: &Path,
    relative: &str,
    format: IntentFormat,
) -> Result<RecoveryIntent, StorageError> {
    let bytes = read_limited(resolve_existing(root, relative)?, MAX_RECOVERY_BYTES)?;
    let intent = match format {
        IntentFormat::Binary => decode_binary(&bytes)?,
        IntentFormat::Legacy => decode_legacy(&bytes)?,
    };
    validate_intent(&intent)?;
    Ok(intent)
}

pub(crate) fn ensure_recovery_capacity(root: &Path) -> Result<(), StorageError> {
    if candidate_names(root)?.len() >= RECOVERY_CANDIDATE_LIMIT {
        return Err(StorageError::RecoveryLimit {
            maximum: RECOVERY_CANDIDATE_LIMIT,
        });
    }
    Ok(())
}

pub(crate) fn recover_interrupted_transaction(root: &Path) -> Result<(), StorageError> {
    let binary = root.join(layout::PENDING_TRANSACTION).exists();
    let legacy = root.join(layout::LEGACY_PENDING_TRANSACTION).exists();
    if binary && legacy {
        return invalid("both binary and legacy pending recovery transactions exist");
    }
    let (pending, format) = if binary {
        (layout::PENDING_TRANSACTION, IntentFormat::Binary)
    } else if legacy {
        (layout::LEGACY_PENDING_TRANSACTION, IntentFormat::Legacy)
    } else {
        return Ok(());
    };
    let intent = read_intent(root, pending, format)?;
    validate_snapshot(root, &intent.previous)?;
    validate_snapshot(root, &intent.candidate)?;

    let candidate_reference =
        page_reference(&intent.candidate.manifest, &intent.candidate.page.id)?;
    let current_revision = read_json::<Page>(root, &candidate_reference.path)
        .map(|page| page.revision)
        .ok();
    let committed = current_revision == Some(intent.candidate.page.revision);
    let touched = touched_files(root, &intent)?;
    if touched.iter().any(|file| file.state == FileState::Outside) {
        // Something other than this transaction wrote a file it touches. Resolve only the
        // transaction's own writes toward the commit point, keep the outside bytes, and keep
        // the intent as a recovery candidate for an explicit decision.
        for file in &touched {
            let (target, holds) = if committed {
                (&file.candidate, file.state == FileState::Candidate)
            } else {
                (&file.previous, file.state == FileState::Previous)
            };
            if let (false, FileState::Previous | FileState::Candidate, Some(target)) =
                (holds, file.state, target)
            {
                write_atomic(root, &file.path, &target.bytes)?;
            }
        }
        return archive_pending(root, pending, format, intent.candidate.page.revision);
    }
    if committed {
        save_to_root(root, &intent.candidate)?;
        return remove_pending(root, pending);
    }

    restore_previous_to_root(root, &intent.previous, &intent.candidate)?;
    archive_pending(root, pending, format, intent.candidate.page.revision)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileState {
    Previous,
    Candidate,
    /// Bytes neither side of the intent would have written, a missing file one side needs, or a
    /// file that cannot be read.
    Outside,
}

/// One canonical file a recovery could write, and what each side of the intent puts there.
struct TouchedFile {
    path: String,
    previous: Option<Expected>,
    candidate: Option<Expected>,
    state: FileState,
}

/// The bytes one side writes to a file. A JSON file another writer formatted differently still
/// holds that side when it parses to the same value.
struct Expected {
    bytes: Vec<u8>,
    json: Option<serde_json::Value>,
}

impl Expected {
    fn holds(&self, on_disk: &[u8]) -> bool {
        on_disk == self.bytes
            || self.json.as_ref().is_some_and(|expected| {
                serde_json::from_slice::<serde_json::Value>(on_disk)
                    .is_ok_and(|found| normalized_json(found) == *expected)
            })
    }
}

/// Numbers compare as values, so `72` and `72.0` written by different serializers agree.
/// Integers stay exact: a float only becomes an integer when it holds one exactly.
fn normalized_json(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    const EXACT: f64 = 9_007_199_254_740_992.0; // 2^53
    match value {
        Value::Number(number) if number.is_i64() || number.is_u64() => Value::Number(number),
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && float.abs() < EXACT => Value::from(float as i64),
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(normalized_json).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, normalized_json(value)))
                .collect(),
        ),
        other => other,
    }
}

/// What each side of `intent` writes to every canonical file of either side, and which of them
/// the file holds now. Ink compares against the exact bytes the envelope carries when it has
/// them, so a layer loaded in a noncanonical encoding still counts as untouched.
fn touched_files(root: &Path, intent: &RecoveryIntent) -> Result<Vec<TouchedFile>, StorageError> {
    let mut files: Vec<(TouchedFile, usize)> = Vec::new();
    for (side, snapshot) in [&intent.previous, &intent.candidate]
        .into_iter()
        .enumerate()
    {
        let ink = intent.ink.as_ref().map(|ink| &ink[side]);
        for (path, maximum) in canonical_paths(snapshot)? {
            let expected = expected_bytes(snapshot, ink, &path)?;
            let index = files
                .iter()
                .position(|(file, _)| file.path == path)
                .unwrap_or_else(|| {
                    files.push((
                        TouchedFile {
                            path,
                            previous: None,
                            candidate: None,
                            state: FileState::Outside,
                        },
                        maximum,
                    ));
                    files.len() - 1
                });
            let side = if side == 0 {
                &mut files[index].0.previous
            } else {
                &mut files[index].0.candidate
            };
            *side = Some(expected);
        }
    }
    Ok(files
        .into_iter()
        .map(|(mut file, maximum)| {
            // An unreadable file is never assumed to be either side.
            let on_disk = root.join(&file.path).exists().then(|| {
                resolve_existing(root, &file.path).and_then(|path| read_limited(path, maximum))
            });
            let holds =
                |expected: &Expected| matches!(&on_disk, Some(Ok(bytes)) if expected.holds(bytes));
            // A file only the candidate references did not exist before the transaction; one
            // only the previous state references is never written by the candidate.
            let previous = match &file.previous {
                Some(expected) => holds(expected),
                None => on_disk.is_none(),
            };
            let candidate = file.candidate.as_ref().is_some_and(holds);
            file.state = if previous {
                FileState::Previous
            } else if candidate {
                FileState::Candidate
            } else {
                FileState::Outside
            };
            file
        })
        .collect())
}

fn expected_bytes(
    snapshot: &NotebookSnapshot,
    ink: Option<&Vec<Vec<u8>>>,
    path: &str,
) -> Result<Expected, StorageError> {
    let json = |bytes: Vec<u8>, value: serde_json::Value| Expected {
        bytes,
        json: Some(normalized_json(value)),
    };
    if path == layout::MANIFEST {
        return Ok(json(
            json_bytes(&snapshot.manifest, true, super::MAX_JSON_BYTES)?,
            serde_json::to_value(&snapshot.manifest)?,
        ));
    }
    if page_reference(&snapshot.manifest, &snapshot.page.id)?.path == path {
        return Ok(json(
            json_bytes(&snapshot.page, true, super::MAX_JSON_BYTES)?,
            serde_json::to_value(&snapshot.page)?,
        ));
    }
    if let Some(reference) = snapshot
        .page
        .ink_layers
        .iter()
        .find(|reference| reference.path == path)
    {
        let index = snapshot
            .ink_layers
            .iter()
            .position(|layer| layer.id == reference.id)
            .ok_or_else(|| invalid_error("recovery ink reference has no layer"))?;
        let layer = &snapshot.ink_layers[index];
        if path.ends_with(".json") {
            return Ok(json(ink_bytes(path, layer)?, serde_json::to_value(layer)?));
        }
        let bytes = match ink.and_then(|ink| ink.get(index)) {
            Some(bytes) => bytes.clone(),
            None => ink_bytes(path, layer)?,
        };
        return Ok(Expected { bytes, json: None });
    }
    snapshot
        .blocks
        .iter()
        .chain(&snapshot.calculations)
        .find(|file| file.path == path)
        .map(|file| Expected {
            bytes: file.bytes.clone(),
            json: None,
        })
        .ok_or_else(|| invalid_error("recovery snapshot does not carry a referenced file"))
}

pub(crate) fn remove_pending_transaction(root: &Path) -> Result<(), StorageError> {
    remove_pending(root, layout::PENDING_TRANSACTION)
}

fn remove_pending(root: &Path, relative: &str) -> Result<(), StorageError> {
    fs::remove_file(resolve_existing(root, relative)?)?;
    Ok(())
}

fn archive_pending(
    root: &Path,
    pending_relative: &str,
    format: IntentFormat,
    revision: u64,
) -> Result<(), StorageError> {
    let pending = resolve_existing(root, pending_relative)?;
    // Recovery is an internal store-owned directory. General notebook-relative paths reject
    // hidden components, so resolve this fixed location directly under the canonical root.
    let recovery =
        crate::paths::ensure_dir(root, &root.join(layout::RECOVERY_DIR), layout::RECOVERY_DIR)?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for suffix in 0..1000 {
        let name = match format {
            IntentFormat::Binary => layout::interrupted_candidate(revision, timestamp, suffix),
            IntentFormat::Legacy => {
                layout::legacy_interrupted_candidate(revision, timestamp, suffix)
            }
        };
        let target = recovery.join(&name);
        if !target.exists() {
            fs::rename(&pending, target)?;
            return Ok(());
        }
    }
    invalid("too many recovery candidates; preserve or remove old candidates before reopening")
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryCandidate {
    pub file_name: String,
    pub page_id: Option<String>,
    pub confirmed_revision: Option<u64>,
    pub candidate_revision: Option<u64>,
    pub error: Option<String>,
}

fn candidate_format(file_name: &str) -> Result<IntentFormat, StorageError> {
    if !layout::is_candidate_name(file_name) {
        return Err(StorageError::InvalidPath(file_name.into()));
    }
    if file_name.ends_with(".bin") {
        Ok(IntentFormat::Binary)
    } else if file_name.ends_with(".json") {
        Ok(IntentFormat::Legacy)
    } else {
        Err(StorageError::InvalidPath(file_name.into()))
    }
}

fn read_candidate(root: &Path, file_name: &str) -> Result<RecoveryIntent, StorageError> {
    let format = candidate_format(file_name)?;
    read_intent(root, &layout::recovery_path(file_name), format)
}

pub fn list_recovery_candidates(
    selected_root: &Path,
) -> Result<Vec<RecoveryCandidate>, StorageError> {
    let root = canonical_root(selected_root)?;
    Ok(candidate_names(&root)?
        .into_iter()
        .map(|file_name| match read_candidate(&root, &file_name) {
            Ok(intent) => RecoveryCandidate {
                file_name,
                page_id: Some(intent.candidate.page.id),
                confirmed_revision: Some(intent.previous.page.revision),
                candidate_revision: Some(intent.candidate.page.revision),
                error: None,
            },
            Err(error) => RecoveryCandidate {
                file_name,
                page_id: None,
                confirmed_revision: None,
                candidate_revision: None,
                error: Some(error.to_string()),
            },
        })
        .collect())
}

fn candidate_names(root: &Path) -> Result<Vec<String>, StorageError> {
    let recovery = root.join(layout::RECOVERY_DIR);
    if !recovery.exists() {
        return Ok(Vec::new());
    }
    let recovery = crate::paths::resolve_dir(root, &recovery, layout::RECOVERY_DIR)?;
    let mut names = Vec::new();
    for entry in fs::read_dir(recovery)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir()
            && let Some(name) = entry.file_name().to_str()
            && layout::is_candidate_name(name)
        {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

pub fn restore_recovery_candidate(
    selected_root: &Path,
    history: &mut NotebookHistory,
    file_name: &str,
) -> Result<HistoryResult, StorageError> {
    let root = canonical_root(selected_root)?;
    let intent = read_candidate(&root, file_name)?;
    let mut candidate = intent.candidate;
    let (current, loaded) = observe_page_loaded(&root, &candidate.page.id, history)?;

    if let Some(reference) = &candidate.page.calculation {
        let current_reference = current
            .page
            .calculation
            .as_ref()
            .ok_or_else(|| invalid_error("recovery page type changed"))?;
        if reference != current_reference {
            return invalid("recovery calculation identity changed");
        }
        let original = intent
            .previous
            .calculations
            .iter()
            .find(|file| file.path == reference.source_path)
            .ok_or_else(|| invalid_error("recovery calculation has no confirmed source"))?;
        let current_file = current
            .calculations
            .iter()
            .find(|file| file.path == reference.source_path)
            .ok_or_else(|| invalid_error("current calculation source is missing"))?;
        if current_file.bytes != original.bytes {
            return Err(StorageError::ExternalChange("calculation changed since this recovery candidate; preserve it before replacing shared parts".into()));
        }
        let current_document = crate::calculation::Calculation::parse(&current_file.bytes)?;
        let file = candidate
            .calculations
            .iter_mut()
            .find(|file| file.path == reference.source_path)
            .ok_or_else(|| invalid_error("recovery calculation source is missing"))?;
        let mut document = crate::calculation::Calculation::parse(&file.bytes)?;
        document.set_revision_after(current_document.revision())?;
        file.bytes = document.bytes()?;
    }
    let current_reference = page_reference(&current.manifest, &candidate.page.id)?;
    let candidate_reference = page_reference(&candidate.manifest, &candidate.page.id)?;
    if current_reference.path != candidate_reference.path {
        return invalid("the recovery candidate no longer matches the notebook layout");
    }
    candidate.manifest = current.manifest.clone();
    candidate.page.revision = current
        .page
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid_error("recovery restore revision overflow"))?;

    let restored = saved_or_forget(
        history,
        save_and_return(
            &root,
            &current,
            &loaded,
            &std::collections::HashSet::new(),
            candidate,
        ),
    )?;
    history.advance(current, &restored);
    // The restore is committed. A candidate that cannot be removed now stays listed to discard
    // later; restoring it again only writes the same content as a newer revision.
    let _ = discard_recovery_candidate(&root, file_name);
    Ok(history_result(restored.snapshot, history))
}

pub fn discard_recovery_candidate(
    selected_root: &Path,
    file_name: &str,
) -> Result<(), StorageError> {
    let root = canonical_root(selected_root)?;
    candidate_format(file_name)?;
    // Unlink the candidate itself, including an unreadable/broken symlink, never its target.
    let recovery = crate::paths::resolve_dir(
        &root,
        &root.join(layout::RECOVERY_DIR),
        layout::RECOVERY_DIR,
    )?;
    fs::remove_file(recovery.join(file_name))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BINARY_INK_SCHEMA_VERSION, PageObject,
        storage::{fixtures::*, *},
    };

    /// The envelope with every layer encoded, and the candidate's encodings.
    fn encode_all(
        previous: &NotebookSnapshot,
        candidate: &NotebookSnapshot,
    ) -> (Vec<u8>, Vec<Vec<u8>>) {
        let (before, after) = (encode_layers(previous), encode_layers(candidate));
        let before_slices = before.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let after_slices = after.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let envelope = encode_intent(
            previous,
            &before_slices,
            candidate,
            &after_slices,
            &vec![None; after.len()],
        )
        .unwrap();
        (envelope, after)
    }

    fn changed(previous: &NotebookSnapshot) -> NotebookSnapshot {
        let mut next = previous.clone().without_assets();
        next.page.revision = previous.page.revision + 1;
        next.manifest.modified_at = "2026-09-10T12:00:00Z".into();
        next.blocks[0].bytes = b"$ interrupted = true $".to_vec();
        next.ink_layers[0].strokes[0].points[0].x = 160.0;
        let PageObject::Image { fields, .. } = &mut next.page.objects[1] else {
            panic!("image object missing");
        };
        fields.x = 144.0;
        next
    }

    #[test]
    fn binary_envelope_round_trips_and_rejects_bad_bounds() {
        let previous = snapshot().without_assets();
        let candidate = changed(&previous);
        let (encoded, _) = encode_all(&previous, &candidate);
        let decoded = decode_binary(&encoded).unwrap();
        assert_eq!(
            decoded.candidate.ink_layers[0].strokes[0].points[0].x,
            160.0
        );
        for end in [0, 7, 15, encoded.len() - 1] {
            assert!(decode_binary(&encoded[..end]).is_err());
        }
        let mut future = encoded.clone();
        future[8..12].copy_from_slice(&3_u32.to_le_bytes());
        assert!(decode_binary(&future).is_err());
        let mut trailing = encoded;
        trailing.push(0);
        assert!(decode_binary(&trailing).is_err());
    }

    /// Finding 3: each candidate layer is encoded once. The blob in the recovery envelope, the
    /// bytes handed to the canonical write, and the `.ink` file on disk are the same bytes.
    #[test]
    fn canonical_ink_bytes_are_the_envelope_candidate_bytes() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let canonical = canonical_root(&root).unwrap();
        let previous = open_notebook(&root).unwrap();
        let candidate = changed(&previous);

        let (envelope, staged) = encode_all(&previous, &candidate);
        assert_eq!(staged.len(), candidate.ink_layers.len());
        assert!(envelope.ends_with(&staged.concat()));
        let decoded = decode_binary(&envelope).unwrap();
        assert_eq!(
            ink_codec::encode(&decoded.candidate.ink_layers[0]).unwrap(),
            staged[0]
        );

        let files = super::super::write::LoadedFiles::read(&canonical, &previous).unwrap();
        save_transactional(&canonical, &previous, &files, &candidate).unwrap();
        assert_eq!(
            fs::read(root.join(&candidate.page.ink_layers[0].path)).unwrap(),
            staged[0]
        );
        assert_eq!(
            open_notebook(&root).unwrap().ink_layers[0].strokes[0].points[0].x,
            160.0
        );
    }

    #[test]
    fn recovers_binary_transactions_at_each_write_boundary() {
        for completed in 0..=4 {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path().join("notebook");
            create_notebook(&root, &snapshot()).unwrap();
            let canonical = canonical_root(&root).unwrap();
            let previous = open_notebook(&root).unwrap();
            let candidate = changed(&previous);
            stage_encoded(&canonical, &previous, &candidate).unwrap();
            if completed >= 1 {
                write_atomic(
                    &canonical,
                    &candidate.blocks[0].path,
                    &candidate.blocks[0].bytes,
                )
                .unwrap();
            }
            if completed >= 2 {
                write_ink(
                    &canonical,
                    &candidate.page.ink_layers[0].path,
                    &candidate.ink_layers[0],
                )
                .unwrap();
            }
            if completed >= 3 {
                write_json(
                    &canonical,
                    &candidate.manifest.pages[0].path,
                    &candidate.page,
                )
                .unwrap();
            }
            if completed >= 4 {
                write_json(&canonical, layout::MANIFEST, &candidate.manifest).unwrap();
            }
            let recovered = open_notebook(&root).unwrap();
            if completed < 3 {
                assert_eq!(recovered.page.revision, previous.page.revision);
                assert_eq!(recovered.ink_layers[0].strokes[0].points[0].x, 80.0);
                assert_eq!(
                    fs::read_dir(root.join(layout::RECOVERY_DIR))
                        .unwrap()
                        .count(),
                    1
                );
            } else {
                assert_eq!(recovered.page.revision, candidate.page.revision);
                assert_eq!(recovered.ink_layers[0].strokes[0].points[0].x, 160.0);
                assert!(!root.join(layout::RECOVERY_DIR).exists());
            }
        }
    }

    #[test]
    fn malformed_or_ambiguous_pending_state_changes_nothing() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let manifest = fs::read(root.join(layout::MANIFEST)).unwrap();
        fs::create_dir_all(root.join(layout::INTERNAL_DIR)).unwrap();
        fs::write(root.join(layout::PENDING_TRANSACTION), b"broken").unwrap();
        assert!(open_notebook(&root).is_err());
        assert_eq!(fs::read(root.join(layout::MANIFEST)).unwrap(), manifest);
        fs::write(root.join(layout::LEGACY_PENDING_TRANSACTION), b"{}").unwrap();
        assert!(
            open_notebook(&root)
                .unwrap_err()
                .to_string()
                .contains("both binary and legacy")
        );
        assert_eq!(fs::read(root.join(layout::MANIFEST)).unwrap(), manifest);
    }

    #[test]
    fn migration_rollback_preserves_unchanged_legacy_ink_bytes() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        let mut legacy = snapshot();
        let version = BINARY_INK_SCHEMA_VERSION - 1;
        legacy.manifest.schema_version = version;
        legacy.page.schema_version = version;
        legacy.ink_layers[0].schema_version = version;
        legacy.page.ink_layers[0].path = layout::legacy_ink_layer_path("page-001", 1);
        create_notebook(&root, &legacy).unwrap();
        let canonical = canonical_root(&root).unwrap();
        let ink_path = root.join(&legacy.page.ink_layers[0].path);
        let mut exact = serde_json::to_vec_pretty(&legacy.ink_layers[0]).unwrap();
        exact.extend_from_slice(b"\r\n");
        fs::write(&ink_path, &exact).unwrap();
        let previous = open_notebook(&root).unwrap();
        let mut candidate = changed(&previous);
        candidate.manifest.schema_version = BINARY_INK_SCHEMA_VERSION;
        candidate.page.schema_version = BINARY_INK_SCHEMA_VERSION;
        candidate.ink_layers[0].schema_version = BINARY_INK_SCHEMA_VERSION;
        candidate.page.ink_layers[0].path = layout::ink_layer_path("page-001", 1);
        stage_encoded(&canonical, &previous, &candidate).unwrap();
        write_ink_new(
            &canonical,
            &candidate.page.ink_layers[0].path,
            &candidate.ink_layers[0],
        )
        .unwrap();
        assert_eq!(
            open_notebook(&root).unwrap().page.revision,
            previous.page.revision
        );
        assert_eq!(fs::read(ink_path).unwrap(), exact);
        assert!(
            list_recovery_candidates(&root).unwrap()[0]
                .file_name
                .ends_with(".bin")
        );
        let orphan = root.join(&candidate.page.ink_layers[0].path);
        let orphan_bytes = fs::read(&orphan).unwrap();
        let archived = list_recovery_candidates(&root).unwrap().remove(0);
        discard_recovery_candidate(&root, &archived.file_name).unwrap();
        let mut history = NotebookHistory::default();
        let observed = observe_notebook(&root, &mut history).unwrap();
        let saved = commit_notebook(&root, &mut history, observed)
            .unwrap()
            .snapshot;
        assert_eq!(fs::read(orphan).unwrap(), orphan_bytes);
        assert_eq!(
            saved.page.ink_layers[0].path,
            "ink/page-001-layer-001-migrated-001.ink"
        );
    }

    #[test]
    fn legacy_same_path_ink_is_rolled_back_and_candidate_can_restore() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        let mut legacy = snapshot();
        let version = BINARY_INK_SCHEMA_VERSION - 1;
        legacy.manifest.schema_version = version;
        legacy.page.schema_version = version;
        legacy.ink_layers[0].schema_version = version;
        legacy.page.ink_layers[0].path = layout::legacy_ink_layer_path("page-001", 1);
        create_notebook(&root, &legacy).unwrap();
        let canonical = canonical_root(&root).unwrap();
        let previous = open_notebook(&root).unwrap();
        let candidate = changed(&previous);
        let intent = LegacyIntent {
            version: 1,
            previous: previous.clone().without_assets(),
            candidate: candidate.clone(),
        };
        fs::create_dir_all(root.join(layout::INTERNAL_DIR)).unwrap();
        fs::write(
            root.join(layout::LEGACY_PENDING_TRANSACTION),
            serde_json::to_vec(&intent).unwrap(),
        )
        .unwrap();
        write_ink(
            &canonical,
            &candidate.page.ink_layers[0].path,
            &candidate.ink_layers[0],
        )
        .unwrap();

        let rolled_back = open_notebook(&root).unwrap();
        assert_eq!(rolled_back.ink_layers[0].strokes[0].points[0].x, 80.0);
        let candidates = list_recovery_candidates(&root).unwrap();
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].file_name.ends_with(".json"));
        let mut history = NotebookHistory::default();
        let restored =
            restore_recovery_candidate(&root, &mut history, &candidates[0].file_name).unwrap();
        assert_eq!(
            restored.snapshot.ink_layers[0].strokes[0].points[0].x,
            160.0
        );
        assert!(restored.snapshot.page.schema_version >= BINARY_INK_SCHEMA_VERSION);

        let previous = open_notebook(&root).unwrap();
        let intent = LegacyIntent {
            version: 1,
            previous: previous.clone().without_assets(),
            candidate: changed(&previous),
        };
        fs::write(
            root.join(layout::LEGACY_PENDING_TRANSACTION),
            serde_json::to_vec(&intent).unwrap(),
        )
        .unwrap();
        open_notebook(&root).unwrap();
        let candidates = list_recovery_candidates(&root).unwrap();
        discard_recovery_candidate(&root, &candidates[0].file_name).unwrap();
        assert!(list_recovery_candidates(&root).unwrap().is_empty());
    }

    #[test]
    fn binary_candidates_list_restore_and_discard() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let canonical = canonical_root(&root).unwrap();
        let previous = open_notebook(&root).unwrap();
        let mut candidate = changed(&previous);
        let mut extra = candidate.ink_layers[0].strokes[0].clone();
        extra.id = "stroke-recovered".into();
        candidate.ink_layers[0].strokes.push(extra);
        stage_encoded(&canonical, &previous, &candidate).unwrap();
        open_notebook(&root).unwrap();
        let candidates = list_recovery_candidates(&root).unwrap();
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].file_name.ends_with(".bin"));
        let mut history = NotebookHistory::default();
        let restored =
            restore_recovery_candidate(&root, &mut history, &candidates[0].file_name).unwrap();
        assert_eq!(restored.snapshot.ink_layers[0].strokes.len(), 2);
        assert!(restored.can_undo);

        let previous = open_notebook(&root).unwrap();
        stage_encoded(&canonical, &previous, &changed(&previous)).unwrap();
        open_notebook(&root).unwrap();
        let candidates = list_recovery_candidates(&root).unwrap();
        discard_recovery_candidate(&root, &candidates[0].file_name).unwrap();
        assert!(list_recovery_candidates(&root).unwrap().is_empty());
    }

    #[test]
    fn full_recovery_directory_blocks_a_commit() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let recovery = root.join(layout::RECOVERY_DIR);
        fs::create_dir_all(&recovery).unwrap();
        for index in 0..RECOVERY_CANDIDATE_LIMIT {
            fs::write(
                recovery.join(layout::interrupted_candidate(2, index as u128, 0)),
                b"preserved",
            )
            .unwrap();
        }
        let mut history = NotebookHistory::default();
        let mut changed = observe_notebook(&root, &mut history).unwrap();
        let PageObject::Image { fields, .. } = &mut changed.page.objects[1] else {
            panic!("image object missing");
        };
        fields.x = 144.0;
        let candidates = list_recovery_candidates(&root).unwrap();
        assert_eq!(candidates.len(), RECOVERY_CANDIDATE_LIMIT);
        assert!(
            candidates
                .iter()
                .all(|candidate| candidate.error.is_some() && candidate.page_id.is_none())
        );
        assert!(commit_notebook(&root, &mut history, changed.clone()).is_err());
        assert_eq!(open_notebook(&root).unwrap().page.revision, 1);
        discard_recovery_candidate(&root, &candidates[0].file_name).unwrap();
        assert_eq!(
            list_recovery_candidates(&root).unwrap().len(),
            RECOVERY_CANDIDATE_LIMIT - 1
        );
        fs::write(recovery.join("notes.txt"), b"keep").unwrap();
        commit_notebook(&root, &mut history, changed).unwrap();
        assert_eq!(fs::read(recovery.join("notes.txt")).unwrap(), b"keep");
    }
    #[test]
    fn interrupted_calculation_writes_roll_back_and_refuse_stale_shared_restore() {
        use crate::calculation::Calculation;
        use crate::storage::{
            CalculationHistory, CellOperation, create_calculation_page, edit_calculation,
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        create_notebook(root, &snapshot()).unwrap();
        let first = create_calculation_page(
            root,
            "2026-11-02T12:00:00Z",
            &PagePosition::Last,
            "Task",
            None,
        )
        .unwrap();
        let second = create_calculation_page(
            root,
            "2026-11-02T12:00:01Z",
            &PagePosition::Last,
            "Part",
            Some(&first.page.id),
        )
        .unwrap();
        let previous = open_page(root, &first.page.id).unwrap();
        let mut candidate = previous.clone();
        let mut document = Calculation::parse(&candidate.calculations[0].bytes).unwrap();
        document.cells[0].source = "recovered = 1".into();
        document.advance_revision().unwrap();
        candidate.calculations[0].bytes = document.bytes().unwrap();
        candidate.page.revision += 1;
        let canonical = canonical_root(root).unwrap();
        stage_encoded(&canonical, &previous, &candidate).unwrap();
        fs::write(
            root.join(&candidate.calculations[0].path),
            &candidate.calculations[0].bytes,
        )
        .unwrap();
        let reopened = open_page(root, &first.page.id).unwrap();
        assert_eq!(
            reopened.calculations[0].bytes,
            previous.calculations[0].bytes
        );
        let recovered = list_recovery_candidates(root).unwrap().remove(0);
        let document = Calculation::parse(&reopened.calculations[0].bytes).unwrap();
        let part = second.page.calculation.as_ref().unwrap().part_id.as_str();
        let cell = document
            .cells
            .iter()
            .find(|cell| cell.part_id() == Some(part))
            .unwrap();
        edit_calculation(
            root,
            &second.page.id,
            &mut CalculationHistory::default(),
            CellOperation::Source {
                cell_id: cell.id.clone(),
                expected_source: "".into(),
                source: "newer = 2".into(),
            },
            "2026-11-02T12:01:00Z",
        )
        .unwrap();
        let saved = fs::read(root.join(&candidate.calculations[0].path)).unwrap();
        assert!(matches!(
            restore_recovery_candidate(root, &mut NotebookHistory::default(), &recovered.file_name),
            Err(StorageError::ExternalChange(_))
        ));
        assert_eq!(
            fs::read(root.join(&candidate.calculations[0].path)).unwrap(),
            saved
        );
        assert_eq!(list_recovery_candidates(root).unwrap().len(), 1);
    }

    /// A source-only change: the candidate's ink is byte-identical to the previous state's.
    fn source_edit(previous: &NotebookSnapshot) -> NotebookSnapshot {
        let mut next = previous.clone().without_assets();
        next.page.revision = previous.page.revision + 1;
        next.blocks[0].bytes = b"$ shared = true $".to_vec();
        next
    }

    fn shared_envelope(previous: &NotebookSnapshot, candidate: &NotebookSnapshot) -> Vec<u8> {
        let ink = ink_codec::encode(&previous.ink_layers[0]).unwrap();
        encode_intent(previous, &[&ink], candidate, &[&ink], &[Some(0)]).unwrap()
    }

    /// Rebuild a version-3 envelope around edited metadata and payload.
    fn reassemble(metadata: &SharedMetadata, payload: &[u8]) -> Vec<u8> {
        let metadata = serde_json::to_vec(metadata).unwrap();
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&SHARED_INK_VERSION.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(metadata.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(&metadata);
        bytes.extend_from_slice(payload);
        bytes
    }

    fn split(envelope: &[u8]) -> (SharedMetadata, Vec<u8>) {
        let end = HEADER_BYTES + read_u32(envelope, 12).unwrap() as usize;
        (
            serde_json::from_slice(&envelope[HEADER_BYTES..end]).unwrap(),
            envelope[end..].to_vec(),
        )
    }

    #[test]
    fn an_unchanged_layer_is_stored_once_and_both_sides_decode_exactly() {
        let previous = snapshot().without_assets();
        let candidate = source_edit(&previous);
        let ink = ink_codec::encode(&previous.ink_layers[0]).unwrap();
        let shared = shared_envelope(&previous, &candidate);
        let (unshared, _) = encode_all(&previous, &candidate);
        assert_eq!(read_u32(&shared, 8).unwrap(), SHARED_INK_VERSION);
        assert_eq!(read_u32(&unshared, 8).unwrap(), FORMAT_VERSION);
        let (metadata, payload) = split(&shared);
        assert_eq!(payload, ink, "one complete payload");
        assert_eq!(metadata.ink_blob_lengths.len(), 1);

        let decoded = decode_binary(&shared).unwrap();
        let [before, after] = decoded.ink.unwrap();
        assert_eq!(
            (before[0].as_slice(), after[0].as_slice()),
            (&ink[..], &ink[..])
        );
        for side in [&decoded.previous, &decoded.candidate] {
            assert_eq!(ink_codec::encode(&side.ink_layers[0]).unwrap(), ink);
        }
        assert_eq!(decoded.candidate.blocks[0].bytes, b"$ shared = true $");

        // Sharing is only for bytes proven identical.
        let mut other = previous.ink_layers[0].clone();
        other.strokes[0].points[0].x = 1.0;
        let other = ink_codec::encode(&other).unwrap();
        assert!(encode_intent(&previous, &[&ink], &candidate, &[&other], &[Some(0)]).is_err());
    }

    #[test]
    fn json_numbers_match_as_values_and_large_integers_stay_exact() {
        let normalized = |text: &str| normalized_json(serde_json::from_str(text).unwrap());
        assert_eq!(normalized("[72, 0.5]"), normalized("[72.0, 0.5]"));
        assert_ne!(
            normalized("9007199254740993"),
            normalized("9007199254740992")
        );
    }

    #[test]
    fn shared_layers_in_another_order_than_the_page_references_decode() {
        let mut previous = snapshot().without_assets();
        let mut second = previous.ink_layers[0].clone();
        second.id = "ink-layer-002".into();
        previous.page.ink_layers.push(crate::InkLayerReference {
            id: second.id.clone(),
            path: "ink/page-001-layer-002.ink".into(),
        });
        previous.ink_layers.insert(0, second);
        let candidate = source_edit(&previous);
        let ink = encode_layers(&previous);
        let slices = ink.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let shared =
            encode_intent(&previous, &slices, &candidate, &slices, &[Some(0), Some(1)]).unwrap();
        assert_eq!(read_u32(&shared, 8).unwrap(), SHARED_INK_VERSION);

        let decoded = decode_binary(&shared).unwrap();
        for side in [&decoded.previous, &decoded.candidate] {
            let ids = side.ink_layers.iter().map(|layer| layer.id.as_str());
            assert_eq!(ids.collect::<Vec<_>>(), ["ink-layer-002", "ink-layer-001"]);
        }

        // A blob whose layer the page does not reference is still refused.
        let (mut metadata, payload) = split(&shared);
        metadata.candidate.snapshot.page.ink_layers[0].id = "ink-layer-002".into();
        assert!(decode_binary(&reassemble(&metadata, &payload)).is_err());
    }

    #[test]
    fn malformed_shared_tables_are_rejected_before_decoding() {
        let previous = snapshot().without_assets();
        let candidate = source_edit(&previous);
        let (metadata, payload) = split(&shared_envelope(&previous, &candidate));
        type Edit = fn(&mut SharedMetadata, &mut Vec<u8>);
        let edits: [(&str, Edit); 7] = [
            ("out of range", |metadata, _| {
                metadata.candidate.ink_layer_blobs[0] = 1
            }),
            ("referenced twice by one side", |metadata, _| {
                metadata.candidate.ink_layer_blobs.push(0);
                metadata
                    .candidate
                    .snapshot
                    .page
                    .ink_layers
                    .push(metadata.candidate.snapshot.page.ink_layers[0].clone());
            }),
            ("unreferenced blob", |metadata, payload| {
                metadata.ink_blob_lengths.push(4);
                payload.extend_from_slice(b"junk");
            }),
            ("length beyond the payload", |metadata, _| {
                metadata.ink_blob_lengths[0] += 1
            }),
            ("trailing bytes", |_, payload| payload.push(0)),
            ("blob of another layer", |metadata, _| {
                metadata.candidate.snapshot.page.ink_layers[0].id = "other-layer".into()
            }),
            ("embedded ink", |metadata, _| {
                metadata.previous.snapshot.ink_layers = vec![handwriting_layer(1, 1)]
            }),
        ];
        for (name, edit) in edits {
            let mut metadata =
                serde_json::from_slice::<SharedMetadata>(&serde_json::to_vec(&metadata).unwrap())
                    .unwrap();
            let mut payload = payload.clone();
            edit(&mut metadata, &mut payload);
            assert!(
                decode_binary(&reassemble(&metadata, &payload)).is_err(),
                "{name}"
            );
        }
    }

    /// A reader that knows only version 2 refuses version 3 by its version check, as it refuses
    /// any newer version: the intent stays pending and nothing canonical is written.
    #[test]
    fn a_newer_pending_envelope_keeps_the_notebook_closed_and_untouched() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let previous = open_notebook(&root).unwrap();
        let mut envelope = shared_envelope(&previous, &source_edit(&previous));
        envelope[8..12].copy_from_slice(&(SHARED_INK_VERSION + 1).to_le_bytes());
        fs::create_dir_all(root.join(layout::INTERNAL_DIR)).unwrap();
        fs::write(root.join(layout::PENDING_TRANSACTION), &envelope).unwrap();
        let before = tree_bytes(&root);
        assert!(
            open_notebook(&root)
                .unwrap_err()
                .to_string()
                .contains("unsupported recovery format version")
        );
        assert_eq!(tree_bytes(&root), before);
    }

    /// The shared intent is self-contained: when an outside writer removes the live ink layer
    /// after the intent was synced, the previous bytes are still in the archived candidate, which
    /// can be restored or discarded explicitly.
    #[test]
    fn a_shared_intent_survives_removal_of_the_live_ink() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let canonical = canonical_root(&root).unwrap();
        let previous = open_notebook(&root).unwrap();
        let ink_path = root.join(&previous.page.ink_layers[0].path);
        let original = fs::read(&ink_path).unwrap();
        let candidate = source_edit(&previous);
        fs::create_dir_all(root.join(layout::INTERNAL_DIR)).unwrap();
        write_atomic(
            &canonical,
            layout::PENDING_TRANSACTION,
            &shared_envelope(&previous, &candidate),
        )
        .unwrap();
        fs::remove_file(&ink_path).unwrap();

        assert!(open_notebook(&root).is_err(), "the live layer is missing");
        assert!(
            !ink_path.exists(),
            "recovery never recreates over an outside removal"
        );
        let archived = list_recovery_candidates(&root).unwrap();
        assert_eq!(archived.len(), 1);
        assert!(archived[0].error.is_none());
        let kept = read_candidate(&canonical, &archived[0].file_name).unwrap();
        let [before, after] = kept.ink.unwrap();
        assert_eq!(before[0], original);
        assert_eq!(after[0], original);

        // Once the layer is back, the candidate restores explicitly; a copy can be discarded.
        fs::write(&ink_path, &original).unwrap();
        let copy = layout::interrupted_candidate(candidate.page.revision, 1, 0);
        let recovery = root.join(layout::RECOVERY_DIR);
        fs::copy(recovery.join(&archived[0].file_name), recovery.join(&copy)).unwrap();
        let mut history = NotebookHistory::default();
        let restored =
            restore_recovery_candidate(&root, &mut history, &archived[0].file_name).unwrap();
        assert_eq!(restored.snapshot.blocks[0].bytes, b"$ shared = true $");
        assert_eq!(fs::read(&ink_path).unwrap(), original);
        discard_recovery_candidate(&root, &copy).unwrap();
        assert!(list_recovery_candidates(&root).unwrap().is_empty());
    }
}
