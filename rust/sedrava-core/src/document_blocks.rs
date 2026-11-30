//! L-DOC native structured blocks, using existing pure action semantics.
//! Immutable logical blocks; explicit IDs are not capabilities.
use crate::{
    document::{Document, MAX_BYTES},
    model::{fail, Error, Result},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};

const MAX_BLOCKS: usize = 256;
const MAX_JSON: usize = 16 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Heading,
    Paragraph,
    Text,
    ListItem,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    pub key: String,
    pub value: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    pub id: String,
    pub kind: BlockKind,
    pub text: Document,
    pub attributes: Vec<Attribute>,
    pub links: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructuredDocument {
    blocks: Arc<Vec<Block>>,
    metadata: Arc<Vec<Attribute>>,
    bytes: usize,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireBlock {
    id: String,
    kind: BlockKind,
    text: String,
    attributes: Vec<Attribute>,
    links: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    schema: u32,
    blocks: Vec<WireBlock>,
    metadata: Vec<Attribute>,
}
fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn attributes_ok(attrs: &[Attribute]) -> bool {
    let mut keys = BTreeSet::new();
    attrs.len() <= 16
        && attrs
            .iter()
            .all(|a| id_ok(&a.key) && a.value.len() <= 1024 && keys.insert(&a.key))
}
fn set_attr(attrs: &mut Vec<Attribute>, key: &str, value: &str) {
    if let Some(a) = attrs.iter_mut().find(|a| a.key == key) {
        a.value = value.into()
    } else {
        attrs.push(Attribute {
            key: key.into(),
            value: value.into(),
        })
    }
}
impl StructuredDocument {
    pub fn new(blocks: Vec<Block>, metadata: Vec<Attribute>) -> Result<Self> {
        if blocks.len() > MAX_BLOCKS || !attributes_ok(&metadata) {
            return fail("E_BLOCKS: structure budget");
        }
        let mut ids = BTreeSet::new();
        let attr_bytes = |attrs: &[Attribute]| {
            attrs
                .iter()
                .map(|a| a.key.len() + a.value.len())
                .sum::<usize>()
        };
        let mut metadata_bytes = attr_bytes(&metadata);
        let mut bytes = 0usize;
        for block in &blocks {
            if !id_ok(&block.id)
                || !ids.insert(&block.id)
                || !attributes_ok(&block.attributes)
                || block.links.len() > 16
            {
                return fail("E_BLOCKS: invalid block or duplicate ID");
            }
            metadata_bytes += block.id.len()
                + attr_bytes(&block.attributes)
                + block.links.iter().map(String::len).sum::<usize>();
            if metadata_bytes > 128 * 1024 {
                return fail("E_BLOCKS: metadata budget");
            }
            bytes = bytes
                .checked_add(block.text.bytes())
                .ok_or_else(|| Error("E_BLOCKS: size overflow".into()))?;
            if bytes > MAX_BYTES {
                return fail("E_BLOCKS: text budget");
            }
        }
        for block in &blocks {
            let mut seen = BTreeSet::new();
            if block
                .links
                .iter()
                .any(|id| !ids.contains(id) || !seen.insert(id))
            {
                return fail("E_BLOCKS: dangling or repeated link");
            }
        }
        let bytes = bytes + metadata_bytes;
        if bytes > MAX_BYTES {
            return fail("E_BLOCKS: aggregate byte budget");
        }
        crate::document::charge(bytes)?;
        Ok(Self {
            blocks: Arc::new(blocks),
            metadata: Arc::new(metadata),
            bytes,
        })
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub fn metadata(&self) -> &[Attribute] {
        &self.metadata
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn count(&self) -> usize {
        self.blocks.len()
    }
    pub fn text(&self, id: &str) -> Result<Document> {
        self.blocks
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.text.clone())
            .ok_or_else(|| Error("E_BLOCKS: unknown block".into()))
    }
    pub fn append(&self, id: &str, kind: &str, text: Document) -> Result<Self> {
        let kind = match kind {
            "heading" => BlockKind::Heading,
            "paragraph" => BlockKind::Paragraph,
            "text" => BlockKind::Text,
            "list_item" => BlockKind::ListItem,
            _ => return fail("E_BLOCKS: unknown block kind"),
        };
        let mut blocks = self.blocks.as_ref().clone();
        blocks.push(Block {
            id: id.into(),
            kind,
            text,
            attributes: vec![],
            links: vec![],
        });
        Self::new(blocks, self.metadata.as_ref().clone())
    }
    pub fn link(&self, id: &str, target: &str) -> Result<Self> {
        let mut blocks = self.blocks.as_ref().clone();
        let block = blocks
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or_else(|| Error("E_BLOCKS: unknown block".into()))?;
        block.links.push(target.into());
        Self::new(blocks, self.metadata.as_ref().clone())
    }
    pub fn attribute(&self, id: &str, key: &str, value: &str) -> Result<Self> {
        let mut blocks = self.blocks.as_ref().clone();
        let block = blocks
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or_else(|| Error("E_BLOCKS: unknown block".into()))?;
        set_attr(&mut block.attributes, key, value);
        Self::new(blocks, self.metadata.as_ref().clone())
    }
    pub fn set_metadata(&self, key: &str, value: &str) -> Result<Self> {
        let mut metadata = self.metadata.as_ref().clone();
        set_attr(&mut metadata, key, value);
        Self::new(self.blocks.as_ref().clone(), metadata)
    }
    pub fn plain(&self) -> serde_json::Value {
        serde_json::json!({"schema":1,"blocks":self.blocks.iter().map(|b|serde_json::json!({"id":b.id,"kind":b.kind,"text":b.text.as_str(),"attributes":b.attributes,"links":b.links})).collect::<Vec<_>>(),"metadata":self.metadata.as_ref()})
    }
    pub(crate) fn from_value(raw: &serde_json::Value) -> Result<Self> {
        let wire: Wire =
            serde_json::from_value(raw.clone()).map_err(|e| Error(format!("E_BLOCKS: {e}")))?;
        Self::from_wire(wire)
    }
    /// Replace one block's text; all other IDs, links and metadata are preserved.
    pub fn replace_text(&self, id: &str, text: Document) -> Result<Self> {
        let mut blocks = self.blocks.as_ref().clone();
        let block = blocks
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or_else(|| Error("E_BLOCKS: unknown block".into()))?;
        block.text = text;
        Self::new(blocks, self.metadata.as_ref().clone())
    }
    pub fn to_json(&self) -> Result<Vec<u8>> {
        let wire = Wire {
            schema: 1,
            blocks: self
                .blocks
                .iter()
                .map(|b| WireBlock {
                    id: b.id.clone(),
                    kind: b.kind,
                    text: b.text.as_str().into(),
                    attributes: b.attributes.clone(),
                    links: b.links.clone(),
                })
                .collect(),
            metadata: self.metadata.as_ref().clone(),
        };
        let raw = serde_json::to_vec(&wire).map_err(|e| Error(format!("E_BLOCKS: {e}")))?;
        if raw.len() > MAX_JSON {
            return fail("E_BLOCKS: JSON byte budget");
        }
        Ok(raw)
    }
    pub fn from_json(raw: &[u8]) -> Result<Self> {
        if raw.len() > MAX_JSON {
            return fail("E_BLOCKS: JSON byte budget");
        }
        // Decode strict typed objects; limit structural token amplification
        // before serde can allocate arbitrary large vectors.
        let mut quoted = false;
        let mut escaped = false;
        let mut tokens = 0usize;
        for &b in raw {
            if quoted {
                if escaped {
                    escaped = false
                } else if b == b'\\' {
                    escaped = true
                } else if b == b'"' {
                    quoted = false
                }
            } else if b == b'"' {
                quoted = true
            } else if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
                tokens += 1;
                if tokens > 100_000 {
                    return fail("E_BLOCKS: JSON structure budget");
                }
            }
        }
        let wire: Wire =
            serde_json::from_slice(raw).map_err(|e| Error(format!("E_BLOCKS: {e}")))?;
        Self::from_wire(wire)
    }
    fn from_wire(wire: Wire) -> Result<Self> {
        if wire.schema != 1 || wire.blocks.len() > MAX_BLOCKS {
            return fail("E_BLOCKS: schema or block budget");
        }
        let mut blocks = Vec::with_capacity(wire.blocks.len());
        for b in wire.blocks {
            blocks.push(Block {
                id: b.id,
                kind: b.kind,
                text: Document::new(&b.text)?,
                attributes: b.attributes,
                links: b.links,
            });
        }
        Self::new(blocks, wire.metadata)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn block(id: &str, kind: BlockKind, text: &str) -> Block {
        Block {
            id: id.into(),
            kind,
            text: Document::new(text).unwrap(),
            attributes: vec![],
            links: vec![],
        }
    }
    #[test]
    fn immutable_blocks_and_roundtrip() {
        let mut para = block("p1", BlockKind::Paragraph, "Русский\n漢😀");
        para.links.push("h1".into());
        let original = StructuredDocument::new(
            vec![
                block("h1", BlockKind::Heading, "Название"),
                para,
                block("l1", BlockKind::ListItem, "Пункт"),
            ],
            vec![Attribute {
                key: "author".into(),
                value: "Test".into(),
            }],
        )
        .unwrap();
        let changed = original
            .replace_text("p1", Document::new("новый абзац").unwrap())
            .unwrap();
        assert_eq!(original.blocks()[0], changed.blocks()[0]);
        assert_eq!(original.blocks()[2], changed.blocks()[2]);
        assert_eq!(original.blocks()[1].id, changed.blocks()[1].id);
        assert_eq!(original.blocks()[1].links, changed.blocks()[1].links);
        assert_ne!(original, changed);
        assert_eq!(
            StructuredDocument::from_json(&changed.to_json().unwrap()).unwrap(),
            changed
        );
        assert!(original
            .replace_text("absent", Document::new("").unwrap())
            .is_err());
        let mut bad = original.blocks().to_vec();
        bad[1].links.push("missing".into());
        assert!(StructuredDocument::new(bad, vec![]).is_err());
        let mut bad = original.blocks().to_vec();
        bad[1].id = "h1".into();
        assert!(StructuredDocument::new(bad, vec![]).is_err());
        assert!(StructuredDocument::from_json(
            br#"{"schema":1,"schema":1,"blocks":[],"metadata":[]}"#
        )
        .is_err());
    }
}
