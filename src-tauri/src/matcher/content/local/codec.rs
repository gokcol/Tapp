//! Per-column cache encoding. Existing TEXT bodies and JSON locations remain
//! readable. Only the bytes stored in SQLite change, never the FTS input.
use super::{Document, MAX_CACHED_TEXT};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use rusqlite::{types::ValueRef, Row};

// Invalid UTF-8 distinguishes this frame from JSON even in a BLOB column.
// Marker + format version, original length (little-endian u32), zlib stream.
const MAGIC: &[u8; 4] = b"\xffTF\x01";
pub(crate) const MIN_BYTES: usize = 1024;
// Large spreadsheets may have more location data than text. Leave exceptional
// larger JSON payloads in the original format rather than dropping coverage.
pub(crate) const MAX_LOCATION_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn packed(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

pub(crate) fn pack(bytes: &[u8]) -> Option<Vec<u8>> {
    if !(MIN_BYTES..=MAX_LOCATION_BYTES).contains(&bytes.len()) {
        return None;
    }
    // Keep the plain format unless the entire frame saves at least 12.5%.
    // compress_vec will stop once it fills this fixed output buffer.
    let limit = bytes.len() - bytes.len() / 8;
    let mut output = Vec::new();
    output.try_reserve_exact(limit).ok()?;
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    let mut encoder = Compress::new(Compression::fast(), true);
    let status = encoder
        .compress_vec(bytes, &mut output, FlushCompress::Finish)
        .ok()?;
    (status == Status::StreamEnd
        && encoder.total_in() == bytes.len() as u64
        && output.len() <= limit)
        .then_some(output)
}

pub(crate) fn unpack(bytes: &[u8], limit: usize) -> Option<Vec<u8>> {
    let payload = bytes.strip_prefix(MAGIC)?;
    let size = u32::from_le_bytes(payload.get(..4)?.try_into().ok()?) as usize;
    if size > limit.min(MAX_LOCATION_BYTES) || bytes.len() >= size {
        return None;
    }
    let input = &payload[4..];
    let mut output = Vec::new();
    output.try_reserve_exact(size).ok()?;
    let mut decoder = Decompress::new(true);
    let status = decoder
        .decompress_vec(input, &mut output, FlushDecompress::Finish)
        .ok()?;
    // Require the complete checksummed stream with no trailing data. Do not
    // trust a length header, or a truncated stream that happens to fill it.
    (status == Status::StreamEnd
        && decoder.total_in() == input.len() as u64
        && output.len() == size)
        .then_some(output)
}

pub(super) struct Cached {
    text: Vec<u8>,
    locations: Vec<u8>,
}

impl Cached {
    // Copy SQLite's borrowed slices while the statement is active. Invalid
    // rows are misses, not database errors that disable the whole index.
    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Option<Self>> {
        let text = match row.get_ref(0)? {
            ValueRef::Text(bytes) if bytes.len() <= MAX_CACHED_TEXT && !packed(bytes) => bytes,
            ValueRef::Blob(bytes) if bytes.len() <= MAX_CACHED_TEXT && packed(bytes) => bytes,
            _ => return Ok(None),
        };
        let ValueRef::Blob(locations) = row.get_ref(1)? else {
            return Ok(None);
        };
        if packed(locations) && locations.len() > MAX_LOCATION_BYTES {
            return Ok(None);
        }
        Ok(Some(Self {
            text: text.to_vec(),
            locations: locations.to_vec(),
        }))
    }

    // Decompress and parse only after releasing the connection mutex.
    pub(super) fn decode(self) -> Option<Document> {
        // Release each compressed buffer before allocating the next column.
        fn column(bytes: Vec<u8>, limit: usize) -> Option<Vec<u8>> {
            if packed(&bytes) {
                unpack(&bytes, limit)
            } else {
                Some(bytes)
            }
        }
        let text = String::from_utf8(column(self.text, MAX_CACHED_TEXT)?).ok()?;
        let locations = column(self.locations, MAX_LOCATION_BYTES)?;
        Some(Document {
            text,
            locations: serde_json::from_slice(&locations).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::content::local::{Index, Lookup, FILE, TEST_INDEX};
    use rusqlite::params;
    use std::sync::atomic::Ordering;

    #[test]
    fn skips_small_or_incompressible_columns_and_round_trips_the_largest_body() {
        assert!(pack(&[0; MIN_BYTES - 1]).is_none());
        let mut seed = 17u32;
        let random: Vec<u8> = (0..8192)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        assert!(pack(&random).is_none());
        let raw = "𐍈".repeat(MAX_CACHED_TEXT / 4);
        let frame = pack(raw.as_bytes()).unwrap();
        assert!(frame.len() <= raw.len() - raw.len() / 8);
        assert_eq!(unpack(&frame, MAX_CACHED_TEXT).unwrap(), raw.as_bytes());
        assert!(unpack(&frame, MAX_CACHED_TEXT - 1).is_none());
    }

    #[test]
    fn rejects_false_lengths_incomplete_checksums_and_trailing_content() {
        let raw = vec![b'x'; 8192];
        let frame = pack(&raw).unwrap();
        for end in [0, 3, 4, 7, 8, frame.len() - 4, frame.len() - 1] {
            assert!(unpack(&frame[..end], MAX_CACHED_TEXT).is_none());
        }
        for size in [0, 1024, 8191, 8193, u32::MAX] {
            let mut bad = frame.clone();
            bad[4..8].copy_from_slice(&size.to_le_bytes());
            assert!(unpack(&bad, MAX_CACHED_TEXT).is_none());
        }
        for offset in [0, 3, 8, frame.len() - 1] {
            let mut bad = frame.clone();
            bad[offset] ^= 1;
            assert!(unpack(&bad, MAX_CACHED_TEXT).is_none());
        }
        let mut trailing = frame.clone();
        trailing.extend_from_slice(&frame);
        assert!(unpack(&trailing, MAX_CACHED_TEXT).is_none());
    }

    #[test]
    fn plain_and_compressed_columns_coexist_with_exact_offsets_and_fts_matches() {
        let _guard = TEST_INDEX.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(FILE);
        let index = Index::connect(&path, None, &Default::default()).unwrap();
        let mut doc = Document::empty();
        for line in 0..1024 {
            doc.locations
                .cells
                .push([doc.text.len() as u32, 0, line, 0]);
            doc.text
                .push_str("Jahresreport İstanbul, España, Straße, e\u{301}, 🌍\n");
        }
        doc.locations.sheets.push("Résumé".into());
        let json = serde_json::to_vec(&doc.locations).unwrap();
        let files = ["legacy", "text-only", "locations-only", "both"].map(|s| temp.path().join(s));
        for file in &files {
            index.store(file, "stamp", &doc);
        }
        index.finish();
        {
            let state = index.state.lock().unwrap();
            let count: i32 = state.db.query_row(
                "SELECT count(*) FROM documents WHERE typeof(body)='blob' AND length(locations)<?",
                [json.len() as i64], |r| r.get(0)).unwrap();
            assert_eq!(count, 4);
            // Restore original columns to simulate a partially upgraded index.
            for id in [1, 3] {
                state
                    .db
                    .execute(
                        "UPDATE documents SET body=? WHERE id=?",
                        params![doc.text, id],
                    )
                    .unwrap();
            }
            for id in [1, 2] {
                state
                    .db
                    .execute(
                        "UPDATE documents SET locations=? WHERE id=?",
                        params![json, id],
                    )
                    .unwrap();
            }
        }
        drop(index);
        let index = Index::connect(&path, Some("rep".into()), &Default::default()).unwrap();
        for file in &files {
            let Lookup::Found(found) = index.lookup(file, "stamp") else {
                panic!("missing cached row")
            };
            assert_eq!(found.text, doc.text);
            assert_eq!(serde_json::to_vec(&found.locations).unwrap(), json);
            assert!(matches!(index.lookup(file, "wrong stamp"), Lookup::Miss));
        }
        // A bad row must not disable unrelated hits.
        {
            let state = index.state.lock().unwrap();
            state
                .db
                .execute(
                    "UPDATE documents SET body=? WHERE id=1",
                    [pack(&[0xff; 2048]).unwrap()],
                )
                .unwrap();
            state
                .db
                .execute(
                    "UPDATE documents SET locations=? WHERE id=2",
                    [MAGIC.as_slice()],
                )
                .unwrap();
        }
        assert!(matches!(index.lookup(&files[0], "stamp"), Lookup::Miss));
        assert!(matches!(index.lookup(&files[1], "stamp"), Lookup::Miss));
        assert!(matches!(index.lookup(&files[3], "stamp"), Lookup::Found(_)));
        assert!(!index.failed.load(Ordering::Relaxed));
    }
}
