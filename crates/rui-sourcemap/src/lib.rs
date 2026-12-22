//! Versioned source maps shared by Cargo builds and diagnostic clients.
//! All offsets are half-open UTF-8 byte ranges, not UTF-16 or display columns.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    ops::Range,
    path::{Path, PathBuf},
};

const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
pub struct SourceMap {
    version: u32,
    source: PathBuf,
    source_id: u64,
    generated_id: u64,
    // Absolute offsets allow binary search without scanning earlier entries.
    segments: Vec<[usize; 4]>,
}

// Stable across toolchains. A freshness check, not an integrity guarantee.
fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |v, b| {
        (v ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

impl SourceMap {
    pub fn new(source: PathBuf, original: &str, generated: &str) -> Self {
        Self {
            version: VERSION,
            source,
            source_id: fingerprint(original),
            generated_id: fingerprint(generated),
            segments: Vec::new(),
        }
    }

    /// Append in generated-token order. Original positions can repeat or move backwards.
    pub fn push(&mut self, generated: Range<usize>, original: Range<usize>) {
        // A single `///` becomes several `#[doc = ...]` tokens. Their spans
        // repeat or nest in both files; retain the original outer association.
        if self.segments.last().is_some_and(|&[start, end, lo, hi]| {
            start <= generated.start
                && generated.end <= end
                && lo <= original.start
                && original.end <= hi
        }) {
            return;
        }
        self.segments
            .push([generated.start, generated.end, original.start, original.end]);
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    fn valid(&self, generated: &str, original: &str) -> bool {
        let mut previous = 0;
        self.version == VERSION
            && fingerprint(original) == self.source_id
            && fingerprint(generated) == self.generated_id
            && self.segments.iter().all(|&[start, end, lo, hi]| {
                let ordered = start >= previous;
                previous = end;
                ordered
                    && start < end
                    && lo < hi
                    && generated.get(start..end).is_some()
                    && original.get(lo..hi).is_some()
            })
    }

    /// Resolve an overlapping token, never a nearby location outside the span.
    pub fn resolve(&self, span: Range<usize>) -> Option<Range<usize>> {
        let i = self.segments.partition_point(|s| s[1] <= span.start);
        let &[start, _, lo, hi] = self.segments.get(i)?;
        (start < span.end && span.start < span.end).then_some(lo..hi)
    }
}

/// A map whose generated and original source contents were checked at load time.
pub struct Document {
    map: SourceMap,
    source: String,
    lines: Vec<usize>,
}

pub struct Location<'a> {
    pub path: &'a Path,
    /// One-based line and Unicode scalar column, matching the build helper.
    pub line: usize,
    pub column: usize,
    pub excerpt: &'a str,
}

impl Document {
    pub fn load(generated: &Path) -> io::Result<Self> {
        let map: SourceMap =
            serde_json::from_slice(&fs::read(generated.with_extension("rs.map"))?)?;
        if map.version != VERSION
            || !map.source.is_absolute()
            || map.source.extension().is_none_or(|e| e != "rui")
            || map.source.file_stem() != generated.file_stem()
        {
            return Err(io::Error::other("unsupported Rui source map"));
        }
        let source = fs::read_to_string(&map.source)?;
        if !map.valid(&fs::read_to_string(generated)?, &source) {
            return Err(io::Error::other("stale or invalid Rui source map"));
        }
        let lines = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Ok(Self { map, source, lines })
    }

    pub fn locate(&self, span: Range<usize>) -> Option<Location<'_>> {
        let start = self.map.resolve(span)?.start;
        let line = self.lines.partition_point(|&offset| offset <= start);
        let base = self.lines[line - 1];
        Some(Location {
            path: &self.map.source,
            line,
            column: self.source[base..start].chars().count() + 1,
            excerpt: self.source[base..].lines().next().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_gaps_and_preserve_nonmonotonic_origins() {
        let mut map = SourceMap::new("Demo.rui".into(), "abc", "c ... a");
        map.push(0..1, 2..3);
        map.push(6..7, 0..1);
        assert!(map.valid("c ... a", "abc"));
        assert_eq!(map.resolve(0..1), Some(2..3));
        assert_eq!(map.resolve(1..6), None);
        assert_eq!(map.resolve(1..7), Some(0..1));
        assert_eq!(map.resolve(6..6), None);
        assert_eq!(map.resolve(7..8), None);
    }

    #[test]
    fn rejects_stale_or_corrupt_files_and_invalid_offsets() {
        let mut map = SourceMap::new("Demo.rui".into(), "名字", "name");
        map.push(0..4, 0..6);
        assert!(map.valid("name", "名字"));
        assert!(!map.valid("name", "姓名"));
        assert!(!map.valid("same", "名字"));
        map.segments[0][2] = 1;
        assert!(!map.valid("name", "名字"));
        map.segments[0][2] = 0;
        map.push(2..3, 0..3);
        assert!(map.valid("name", "名字"));
        assert_eq!(map.segments.len(), 1);
        map.segments.push([2, 3, 0, 3]);
        assert!(!map.valid("name", "名字"));
    }
}
