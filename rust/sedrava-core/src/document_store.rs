//! Platform-neutral contract candidate, not an OS implementation.
//! Object names are supplied by an authorized broker, never capabilities.
use crate::{
    document::{Document, MAX_BYTES},
    model::{fail, Error, Result},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub const MAX_OBJECT_BYTES: usize = 64 * 1024;
pub const MAX_OBJECTS_PER_WRITE: usize = 32;
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub id: String,
    pub bytes: u32,
    pub sha256: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub bytes: u32,
    pub sha256: String,
    pub segments: Vec<Segment>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectWrite {
    pub id: String,
    pub expected_version: Option<u64>,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Prepared {
    pub request_id: String,
    pub expected_generation: u64,
    pub manifest_id: String,
    pub writes: Vec<ObjectWrite>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectValue {
    pub id: String,
    pub version: u64,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub generation: u64,
    pub manifest: ObjectValue,
    pub segments: Vec<ObjectValue>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommitOutcome {
    Committed {
        generation: u64,
        manifest_version: u64,
    },
    Conflict,
    Denied,
    Rejected,
    Unknown,
}
/// A capability is an opaque adapter-owned type. Snapshot must be consistent;
/// commit must atomically CAS all writes/generation, persist request identity
/// and never reuse it with different bytes. Unknown is not permission to retry.
pub trait DocumentStore {
    type Capability;
    fn snapshot(&mut self, cap: &Self::Capability, manifest_id: &str) -> Result<Snapshot>;
    fn commit(&mut self, cap: &Self::Capability, prepared: &Prepared) -> CommitOutcome;
    fn receipt(&mut self, cap: &Self::Capability, request_id: &str) -> CommitOutcome;
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn sha(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn chunks(s: &str) -> Result<Vec<&str>> {
    let mut result = Vec::new();
    let mut start = 0;
    while start < s.len() {
        let mut end = (start + MAX_OBJECT_BYTES).min(s.len());
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        result.push(&s[start..end]);
        start = end;
        if result.len() >= MAX_OBJECTS_PER_WRITE {
            return fail("E_DOC_STORE: one-generation object budget exceeded");
        }
    }
    Ok(result)
}
pub fn segment_count(d: &Document) -> Result<usize> {
    Ok(chunks(d.as_str())?.len())
}
/// The broker allocates fresh object IDs; None means create-only, not wildcard.
/// The manifest CAS is in the SAME transaction as all segment creates.
pub fn prepare(
    d: &Document,
    manifest_id: &str,
    expected_version: Option<u64>,
    expected_generation: u64,
    request_id: &str,
    segment_ids: &[String],
) -> Result<Prepared> {
    if !id(manifest_id)
        || !id(request_id)
        || matches!(expected_version, Some(0 | u64::MAX))
        || expected_generation == u64::MAX
    {
        return fail("E_DOC_STORE: invalid identity or version");
    }
    let parts = chunks(d.as_str())?;
    if parts.len() != segment_ids.len() {
        return fail("E_DOC_STORE: segment ID count mismatch");
    }
    let mut seen = BTreeSet::from([manifest_id]);
    if segment_ids
        .iter()
        .any(|x| !id(x) || !seen.insert(x.as_str()))
    {
        return fail("E_DOC_STORE: duplicate or invalid ID");
    }
    let mut manifest = Manifest {
        schema: 1,
        bytes: d.bytes() as u32,
        sha256: sha(d.as_str().as_bytes()),
        segments: vec![],
    };
    let mut writes = vec![];
    for (part, id) in parts.iter().zip(segment_ids) {
        let bytes = part.as_bytes().to_vec();
        manifest.segments.push(Segment {
            id: id.clone(),
            bytes: bytes.len() as u32,
            sha256: sha(&bytes),
        });
        writes.push(ObjectWrite {
            id: id.clone(),
            expected_version: None,
            bytes,
        });
    }
    let raw = serde_json::to_vec(&manifest).map_err(|e| Error(format!("E_DOC_STORE: {e}")))?;
    if raw.len() > MAX_OBJECT_BYTES {
        return fail("E_DOC_STORE: manifest object budget");
    }
    writes.push(ObjectWrite {
        id: manifest_id.into(),
        expected_version,
        bytes: raw,
    });
    Ok(Prepared {
        request_id: request_id.into(),
        expected_generation,
        manifest_id: manifest_id.into(),
        writes,
    })
}
impl Prepared {
    /// Validate untrusted prepared batches before adapter authorization/CAS.
    /// This does not grant permission, reserve a generation, or perform I/O.
    pub fn validate(&self) -> Result<()> {
        if !id(&self.request_id)
            || !id(&self.manifest_id)
            || self.expected_generation == u64::MAX
            || self.writes.is_empty()
            || self.writes.len() > MAX_OBJECTS_PER_WRITE
        {
            return fail("E_DOC_STORE: invalid prepared batch");
        }
        let manifest = self.writes.last().unwrap();
        if manifest.id != self.manifest_id
            || matches!(manifest.expected_version, Some(0 | u64::MAX))
            || self.writes[..self.writes.len() - 1]
                .iter()
                .any(|w| w.expected_version.is_some())
        {
            return fail("E_DOC_STORE: invalid CAS or order");
        }
        let value = |w: &ObjectWrite, version| ObjectValue {
            id: w.id.clone(),
            version,
            bytes: w.bytes.clone(),
        };
        if self.writes.iter().any(|w| w.bytes.len() > MAX_OBJECT_BYTES) {
            return fail("E_DOC_STORE: object byte budget");
        }
        let snap = Snapshot {
            generation: self.expected_generation + 1,
            manifest: value(manifest, manifest.expected_version.unwrap_or(0) + 1),
            segments: self.writes[..self.writes.len() - 1]
                .iter()
                .map(|w| value(w, 1))
                .collect(),
        };
        restore(&snap)?;
        Ok(())
    }
}
/// The adapter must supply a single authorized snapshot. This verifies contents
/// and identity, not authorization or the actual storage generation guarantee.
pub fn restore(s: &Snapshot) -> Result<Document> {
    if !id(&s.manifest.id) || s.manifest.version == 0 || s.manifest.bytes.len() > MAX_OBJECT_BYTES {
        return fail("E_DOC_STORE: invalid manifest object");
    }
    let m: Manifest = serde_json::from_slice(&s.manifest.bytes)
        .map_err(|e| Error(format!("E_DOC_STORE: {e}")))?;
    if m.schema != 1
        || m.bytes as usize > MAX_BYTES
        || m.segments.len() >= MAX_OBJECTS_PER_WRITE
        || m.segments.len() != s.segments.len()
    {
        return fail("E_DOC_STORE: invalid manifest bounds");
    }
    let mut seen = BTreeSet::from([s.manifest.id.as_str()]);
    let mut data = Vec::new();
    data.try_reserve_exact(m.bytes as usize)
        .map_err(|_| Error("E_DOC_STORE: allocation failed".into()))?;
    for (desc, part) in m.segments.iter().zip(&s.segments) {
        if !id(&desc.id)
            || !seen.insert(desc.id.as_str())
            || desc.id != part.id
            || part.version != 1
            || part.bytes.is_empty()
            || part.bytes.len() > MAX_OBJECT_BYTES
            || desc.bytes as usize != part.bytes.len()
            || desc.sha256 != sha(&part.bytes)
            || std::str::from_utf8(&part.bytes).is_err()
            || data.len() + part.bytes.len() > m.bytes as usize
        {
            return fail("E_DOC_STORE: invalid segment or digest");
        }
        data.extend_from_slice(&part.bytes);
    }
    if data.len() != m.bytes as usize || m.sha256 != sha(&data) {
        return fail("E_DOC_STORE: document digest mismatch");
    }
    Document::from_utf8(&data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_mib_roundtrip_and_tamper_refusal() {
        let unit = "Русский English 漢字 العربية 👩‍👩‍👦 е\u{301}\n";
        let d = Document::new(&unit.repeat(1024 * 1024 / unit.len() + 1)).unwrap();
        let count = segment_count(&d).unwrap();
        assert!(count + 1 <= MAX_OBJECTS_PER_WRITE);
        let ids = (0..count).map(|i| format!("part-{i}")).collect::<Vec<_>>();
        let p = prepare(&d, "manifest", Some(7), 42, "request-1", &ids).unwrap();
        assert_eq!(p.writes.len(), count + 1);
        let value = |w: &ObjectWrite, version| ObjectValue {
            id: w.id.clone(),
            version,
            bytes: w.bytes.clone(),
        };
        let snapshot = Snapshot {
            generation: 43,
            manifest: value(p.writes.last().unwrap(), 8),
            segments: p.writes[..count].iter().map(|w| value(w, 1)).collect(),
        };
        assert_eq!(restore(&snapshot).unwrap(), d);
        let mut invalid = snapshot.clone();
        invalid.segments[0].bytes[0] ^= 1;
        assert!(restore(&invalid).is_err());
        let mut invalid = snapshot.clone();
        invalid.segments[0].version = 2;
        assert!(restore(&invalid).is_err());
        let mut invalid = snapshot.clone();
        invalid.segments.swap(0, 1);
        assert!(restore(&invalid).is_err());
        assert!(prepare(&d, "manifest", Some(7), 42, "request-1", &[]).is_err());
        assert!(segment_count(&Document::new(&"a".repeat(MAX_BYTES)).unwrap()).is_err());
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;
    use std::collections::BTreeMap;
    // Test double only: this is NOT SedravaOS or a production storage backend.
    #[derive(PartialEq, Eq)]
    struct Cap(bool);
    #[derive(Default)]
    struct Mock {
        generation: u64,
        objects: BTreeMap<String, ObjectValue>,
        receipts: BTreeMap<String, (Prepared, CommitOutcome)>,
        lose_response: bool,
    }
    impl DocumentStore for Mock {
        type Capability = Cap;
        fn snapshot(&mut self, cap: &Cap, manifest_id: &str) -> Result<Snapshot> {
            if !cap.0 {
                return fail("denied");
            }
            let manifest = self
                .objects
                .get(manifest_id)
                .cloned()
                .ok_or_else(|| Error("missing".into()))?;
            let m: Manifest =
                serde_json::from_slice(&manifest.bytes).map_err(|e| Error(e.to_string()))?;
            let segments = m
                .segments
                .iter()
                .map(|p| {
                    self.objects
                        .get(&p.id)
                        .cloned()
                        .ok_or_else(|| Error("missing segment".into()))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Snapshot {
                generation: self.generation,
                manifest,
                segments,
            })
        }
        fn commit(&mut self, cap: &Cap, p: &Prepared) -> CommitOutcome {
            if !cap.0 {
                return CommitOutcome::Denied;
            }
            if p.validate().is_err() {
                return CommitOutcome::Rejected;
            }
            if let Some((old, outcome)) = self.receipts.get(&p.request_id) {
                return if old == p {
                    outcome.clone()
                } else {
                    CommitOutcome::Rejected
                };
            }
            if p.expected_generation != self.generation
                || p.writes
                    .iter()
                    .any(|w| self.objects.get(&w.id).map(|v| v.version) != w.expected_version)
            {
                return CommitOutcome::Conflict;
            }
            let mut next = self.objects.clone();
            for w in &p.writes {
                next.insert(
                    w.id.clone(),
                    ObjectValue {
                        id: w.id.clone(),
                        version: w.expected_version.unwrap_or(0) + 1,
                        bytes: w.bytes.clone(),
                    },
                );
            }
            let manifest_version = next[&p.manifest_id].version;
            self.objects = next;
            self.generation += 1;
            let receipt = CommitOutcome::Committed {
                generation: self.generation,
                manifest_version,
            };
            self.receipts
                .insert(p.request_id.clone(), (p.clone(), receipt.clone()));
            if self.lose_response {
                self.lose_response = false;
                CommitOutcome::Unknown
            } else {
                receipt
            }
        }
        fn receipt(&mut self, cap: &Cap, id: &str) -> CommitOutcome {
            if !cap.0 {
                return CommitOutcome::Denied;
            }
            self.receipts
                .get(id)
                .map(|(_, r)| r.clone())
                .unwrap_or(CommitOutcome::Unknown)
        }
    }
    #[test]
    fn capability_cas_lost_response_and_receipt_contract() {
        let yes = Cap(true);
        let no = Cap(false);
        let mut store = Mock::default();
        let a = Document::new("первый").unwrap();
        let b = Document::new("второй").unwrap();
        let p = prepare(&a, "m", None, 0, "r1", &["s1".into()]).unwrap();
        assert_eq!(store.commit(&no, &p), CommitOutcome::Denied);
        assert!(store.objects.is_empty());
        store.lose_response = true;
        assert_eq!(store.commit(&yes, &p), CommitOutcome::Unknown);
        assert_eq!(
            store.receipt(&yes, "r1"),
            CommitOutcome::Committed {
                generation: 1,
                manifest_version: 1
            }
        );
        assert_eq!(store.receipt(&no, "r1"), CommitOutcome::Denied);
        assert_eq!(store.generation, 1);
        assert_eq!(restore(&store.snapshot(&yes, "m").unwrap()).unwrap(), a);
        assert!(store.snapshot(&no, "m").is_err());
        let stale = prepare(&b, "m", Some(1), 0, "r2", &["s2".into()]).unwrap();
        assert_eq!(store.commit(&yes, &stale), CommitOutcome::Conflict);
        assert!(!store.objects.contains_key("s2"));
        let p2 = prepare(&b, "m", Some(1), 1, "r3", &["s2".into()]).unwrap();
        assert_eq!(
            store.commit(&yes, &p2),
            CommitOutcome::Committed {
                generation: 2,
                manifest_version: 2
            }
        );
        assert_eq!(
            store.commit(&yes, &p2),
            CommitOutcome::Committed {
                generation: 2,
                manifest_version: 2
            }
        );
        assert_eq!(store.generation, 2);
        let mut bad = p2.clone();
        bad.writes[0].bytes[0] ^= 1;
        assert_eq!(store.commit(&yes, &bad), CommitOutcome::Rejected);
        assert_eq!(restore(&store.snapshot(&yes, "m").unwrap()).unwrap(), b);
        assert_eq!(store.objects["s1"].bytes, a.as_str().as_bytes());
    }
}
