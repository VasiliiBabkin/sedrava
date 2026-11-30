//! L-DOC native preview: immutable bounded UTF-8 large text. No I/O here.
use crate::model::{fail, Error, Result};
use std::{cell::Cell, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_WORK: usize = 64 * 1024 * 1024;
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
thread_local! { static WORK: Cell<Option<usize>> = const { Cell::new(None) }; }
/// Nested evaluation shares the outer operation budget; RAII restores it on exit.
pub fn budgeted<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    WORK.with(|work| {
        if work.get().is_some() {
            return f();
        }
        struct Reset<'a>(&'a Cell<Option<usize>>);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.set(None);
            }
        }
        work.set(Some(MAX_WORK));
        let _reset = Reset(work);
        f()
    })
}
pub(crate) fn charge(n: usize) -> Result<()> {
    WORK.with(|work| {
        if let Some(left) = work.get() {
            work.set(Some(left.checked_sub(n).ok_or_else(|| {
                Error("E_DOCUMENT: work budget exceeded".into())
            })?));
        }
        Ok(())
    })
}
fn size(n: usize) -> Result<()> {
    if n > MAX_BYTES {
        return fail("E_DOCUMENT: UTF-8 byte budget exceeded");
    }
    Ok(())
}
fn index(n: i32) -> Result<usize> {
    usize::try_from(n).map_err(|_| Error("E_DOCUMENT: negative index".into()))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document(Arc<str>);
impl Document {
    pub fn new(s: &str) -> Result<Self> {
        size(s.len())?;
        charge(s.len())?;
        Ok(Self(Arc::from(s)))
    }
    pub fn from_utf8(b: &[u8]) -> Result<Self> {
        size(b.len())?;
        Self::new(std::str::from_utf8(b).map_err(|_| Error("E_DOCUMENT: invalid UTF-8".into()))?)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn bytes(&self) -> usize {
        self.0.len()
    }
    pub fn scalars(&self) -> Result<i32> {
        charge(self.bytes())?;
        Ok(self.0.chars().count() as i32)
    }
    pub fn graphemes(&self) -> Result<i32> {
        charge(self.bytes())?;
        Ok(self.0.graphemes(true).count() as i32)
    }
    fn bounds(&self, start: i32, end: i32) -> Result<(usize, usize)> {
        let a = index(start)?;
        let b = index(end)?;
        if a > b {
            return fail("E_DOCUMENT: reversed range");
        }
        charge(self.bytes())?;
        let mut begin = None;
        for (i, offset) in self
            .0
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(self.bytes()))
            .enumerate()
        {
            if i == a {
                begin = Some(offset);
            }
            if i == b {
                return Ok((begin.unwrap(), offset));
            }
        }
        fail("E_DOCUMENT: grapheme index out of bounds")
    }
    pub fn slice(&self, start: i32, end: i32) -> Result<Self> {
        let (a, b) = self.bounds(start, end)?;
        Self::new(&self.0[a..b])
    }
    pub fn replace(&self, start: i32, end: i32, other: &Self) -> Result<Self> {
        let (a, b) = self.bounds(start, end)?;
        let n = self.bytes() - (b - a) + other.bytes();
        size(n)?;
        charge(n.saturating_mul(2))?;
        let mut result = String::new();
        result
            .try_reserve_exact(n)
            .map_err(|_| Error("E_DOCUMENT: allocation failed".into()))?;
        result.push_str(&self.0[..a]);
        result.push_str(other.as_str());
        result.push_str(&self.0[b..]);
        Ok(Self(Arc::from(result)))
    }
    pub fn concat(&self, other: &Self) -> Result<Self> {
        let n = self.bytes() + other.bytes();
        size(n)?;
        charge(n.saturating_mul(2))?;
        let mut result = String::new();
        result
            .try_reserve_exact(n)
            .map_err(|_| Error("E_DOCUMENT: allocation failed".into()))?;
        result.push_str(self.as_str());
        result.push_str(other.as_str());
        Ok(Self(Arc::from(result)))
    }
    /// Linear KMP plus two monotonic grapheme-boundary streams. Reject partial
    /// cluster matches without hiding overlapping valid matches. Accepted matches
    /// do not overlap. No normalization or case folding.
    fn matches(
        &self,
        needle: &Self,
        mut visit: impl FnMut(usize, usize, usize) -> Result<bool>,
    ) -> Result<()> {
        let pat = needle.as_str().as_bytes();
        if pat.is_empty() {
            return fail("E_DOCUMENT: empty search pattern");
        }
        charge(self.bytes().saturating_mul(6) + pat.len().saturating_mul(5))?;
        if pat.len() > self.bytes() {
            return Ok(());
        }
        let mut prefix = Vec::<u32>::new();
        prefix
            .try_reserve_exact(pat.len())
            .map_err(|_| Error("E_DOCUMENT: allocation failed".into()))?;
        prefix.resize(pat.len(), 0);
        let mut j = 0;
        for i in 1..pat.len() {
            while j > 0 && pat[i] != pat[j] {
                j = prefix[j - 1] as usize;
            }
            if pat[i] == pat[j] {
                j += 1;
            }
            prefix[i] = j as u32;
        }
        let bounds = || {
            self.0
                .grapheme_indices(true)
                .map(|(i, _)| i)
                .chain(std::iter::once(self.bytes()))
                .enumerate()
                .peekable()
        };
        let mut starts = bounds();
        let mut ends = bounds();
        j = 0;
        for (i, &byte) in self.0.as_bytes().iter().enumerate() {
            while j > 0 && byte != pat[j] {
                j = prefix[j - 1] as usize;
            }
            if byte == pat[j] {
                j += 1;
            }
            if j == pat.len() {
                let end = i + 1;
                let start = end - pat.len();
                while starts.peek().is_some_and(|(_, p)| *p < start) {
                    starts.next();
                }
                while ends.peek().is_some_and(|(_, p)| *p < end) {
                    ends.next();
                }
                if let Some(&(index, p)) = starts.peek() {
                    if p == start && ends.peek().is_some_and(|(_, p)| *p == end) {
                        if !visit(start, end, index)? {
                            return Ok(());
                        }
                        j = 0;
                        continue;
                    }
                }
                j = prefix[j - 1] as usize;
            }
        }
        Ok(())
    }
    pub fn find(&self, needle: &Self) -> Result<i32> {
        let mut found = -1;
        self.matches(needle, |_, _, i| {
            found = i as i32;
            Ok(false)
        })?;
        Ok(found)
    }
    pub fn replace_all(&self, needle: &Self, other: &Self) -> Result<Self> {
        let mut output = String::new();
        let mut copied = 0;
        self.matches(needle, |start, end, _| {
            let n = output
                .len()
                .checked_add(start - copied)
                .and_then(|n| n.checked_add(other.bytes()))
                .ok_or_else(|| Error("E_DOCUMENT: size overflow".into()))?;
            size(n)?;
            charge(other.bytes())?;
            output
                .try_reserve(n - output.len())
                .map_err(|_| Error("E_DOCUMENT: allocation failed".into()))?;
            output.push_str(&self.0[copied..start]);
            output.push_str(other.as_str());
            copied = end;
            Ok(true)
        })?;
        size(output.len() + self.bytes() - copied)?;
        output
            .try_reserve(self.bytes() - copied)
            .map_err(|_| Error("E_DOCUMENT: allocation failed".into()))?;
        output.push_str(&self.0[copied..]);
        charge(output.len())?;
        Ok(Self(Arc::from(output)))
    }
}
/// Fail closed for generators until they have equivalent resource semantics.
pub fn uses_document(program: &crate::model::Program) -> bool {
    fn has(kind: &crate::model::Kind) -> bool {
        use crate::model::Kind;
        match kind {
            Kind::Document | Kind::Blocks => true,
            Kind::Function { parameters, result } => parameters.iter().any(has) || has(result),
            _ => false,
        }
    }
    use crate::model::{Expr, Stmt, Widget};
    fn expr(e: &Expr) -> bool {
        match e {
            Expr::Call { name, args, kwargs } => {
                matches!(
                    name.as_str(),
                    "document"
                        | "blocks"
                        | "block_count"
                        | "block_add"
                        | "block_text"
                        | "block_replace"
                        | "block_link"
                        | "block_attribute"
                        | "block_metadata"
                        | "doc_bytes"
                        | "doc_scalars"
                        | "doc_length"
                        | "doc_slice"
                        | "doc_delete"
                        | "doc_replace"
                        | "doc_insert"
                        | "doc_concat"
                        | "doc_find"
                        | "doc_replace_all"
                ) || args.iter().any(expr)
                    || kwargs.iter().any(|(_, v)| expr(v))
            }
            Expr::Attr(v, _) | Expr::Unary(_, v) => expr(v),
            Expr::Binary(_, a, b) => expr(a) || expr(b),
            Expr::Conditional(a, b, c) => expr(a) || expr(b) || expr(c),
            _ => false,
        }
    }
    fn stmt(s: &Stmt) -> bool {
        match s {
            Stmt::Assign(_, e) | Stmt::Let(_, e) | Stmt::Require(e) => expr(e),
            Stmt::Branch(e, a, b) => expr(e) || a.iter().any(stmt) || b.iter().any(stmt),
            Stmt::While(e, _, a) => expr(e) || a.iter().any(stmt),
            Stmt::Match(e, arms) => expr(e) || arms.iter().any(|a| a.body.iter().any(stmt)),
        }
    }
    program.types.values().any(has)
        || program.derives.iter().any(|(_, e)| expr(e))
        || program.functions.values().any(|f| expr(&f.body))
        || program.actions.values().flatten().any(stmt)
        || program.rules.iter().any(expr)
        || program.tests.iter().any(|t| expr(&t.expected))
        || program.screens.values().any(|s| {
            s.guard.as_ref().is_some_and(expr)
                || s.widgets
                    .iter()
                    .any(|w| matches!(w,Widget::Display(e) if expr(e)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, transition, Value};
    #[test]
    fn unicode_clusters_and_literal_search() {
        let d = Document::new("Aе\u{301}👩‍👩‍👦\r\n漢العربية").unwrap();
        assert_eq!(d.slice(1, 2).unwrap().as_str(), "е\u{301}");
        assert_eq!(d.slice(2, 3).unwrap().as_str(), "👩‍👩‍👦");
        assert_eq!(d.slice(3, 4).unwrap().as_str(), "\r\n");
        assert_eq!(d.find(&Document::new("е").unwrap()).unwrap(), -1);
        assert_eq!(d.find(&Document::new("👩‍👩‍👦").unwrap()).unwrap(), 2);
        assert_eq!(
            d.replace_all(&Document::new("е").unwrap(), &Document::new("X").unwrap())
                .unwrap(),
            d
        );
        assert_eq!(
            Document::new("aaaa")
                .unwrap()
                .replace_all(&Document::new("aa").unwrap(), &Document::new("b").unwrap())
                .unwrap()
                .as_str(),
            "bb"
        );
        assert!(d.slice(-1, 2).is_err());
        assert!(d.slice(3, 2).is_err());
        assert!(d.slice(0, 100).is_err());
        assert!(d.find(&Document::new("").unwrap()).is_err());
        assert!(Document::from_utf8(&[0xc0, 0x80]).is_err());
        assert!(Document::from_utf8(&[0xed, 0xa0, 0x80]).is_err());
        assert_eq!(Document::new("").unwrap().slice(0, 0).unwrap().bytes(), 0);
    }
    #[test]
    fn transaction_budget_and_snapshot() {
        let p=parse("app \"Writer\"\nstate body = document(\"\")\npersist body\nstate flag = true\npersist flag\naction edit:\n    body = doc_insert(body, 0, document(\"Я\"))\naction bad:\n    body = doc_insert(body, 0, document(\"X\"))\n    flag = false\naction overflow:\n    body = doc_concat(body, body)\n    body = doc_concat(body, body)\nrule flag\n").unwrap();
        let mut state = p.states.clone();
        let raw = "x".repeat(1024 * 1024);
        let d = Document::new(&raw).unwrap();
        assert!(Arc::ptr_eq(&d.0, &d.clone().0));
        state.insert("body".into(), Value::Document(d));
        let (candidate, ok) = transition(&p, &state, "edit").unwrap();
        assert!(ok);
        let Value::Document(changed) = &candidate["body"] else {
            panic!()
        };
        assert_eq!(changed.bytes(), raw.len() + 2);
        let (refused, ok) = transition(&p, &state, "bad").unwrap();
        assert!(!ok);
        assert_eq!(refused, state);
        assert!(transition(&p, &state, "overflow").is_err());
        let snap = crate::snapshot::serialize_state(&p, &candidate).unwrap();
        assert_eq!(
            crate::snapshot::restore_snapshot(&p, &snap).unwrap(),
            candidate
        );
        assert!(Document::new(&"x".repeat(MAX_BYTES + 1)).is_err());
        assert!(budgeted(|| {
            charge(MAX_WORK - 1)?;
            changed.graphemes()?;
            Ok(())
        })
        .is_err());
        assert_eq!(changed.bytes(), raw.len() + 2);
    }
    #[test]
    fn unsupported_targets_fail_closed() {
        let p=parse("app \"X\"\nstate flag = true\naction set:\n    flag = doc_length(document(\"a\")) == 1\nscreen main:\n    text \"Hi\"\n").unwrap();
        assert!(uses_document(&p));
        assert!(crate::web::generate_web(&p).is_err());
        assert!(crate::android::generate(&p, "org.sedrava.test").is_err());
    }
}
