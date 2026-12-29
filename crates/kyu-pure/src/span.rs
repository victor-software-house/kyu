//! Fast `UTF-8` byte-offset to line/column mapping and `File.comments` doc
//! attachment for `kyu-pure`.

use std::collections::BTreeMap;

use kyu_ir::{ByteRange, SourceSpan};
use rscue_core::Span;
use rscue_parser::{AstArena, Comment};

/// Precomputed line starts for `O(log N)` span conversion.
pub(crate) struct LineIndex<'a> {
    file: &'a str,
    source: &'a str,
    line_starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub(crate) fn new(file: &'a str, source: &'a str) -> Self {
        let mut line_starts = vec![0usize];
        for (idx, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(idx.saturating_add(1));
            }
        }
        Self {
            file,
            source,
            line_starts,
        }
    }

    pub(crate) fn line_col(&self, offset: usize) -> (u32, u32) {
        let clamped = offset.min(self.source.len());
        let line_idx = self
            .line_starts
            .partition_point(|&start| start <= clamped)
            .saturating_sub(1);
        let line_start = self.line_starts.get(line_idx).copied().unwrap_or(0);
        let line = u32::try_from(line_idx)
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        let col = u32::try_from(clamped.saturating_sub(line_start))
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        (line, col)
    }

    /// Returns true if only whitespace precedes `offset` on its source line.
    pub(crate) fn is_line_leading(&self, offset: usize) -> bool {
        let clamped = offset.min(self.source.len());
        let line_idx = self
            .line_starts
            .partition_point(|&start| start <= clamped)
            .saturating_sub(1);
        let line_start = self.line_starts.get(line_idx).copied().unwrap_or(0);
        self.source
            .get(line_start..clamped)
            .is_some_and(|prefix| prefix.trim().is_empty())
    }

    pub(crate) fn source_span(&self, span: Span) -> SourceSpan {
        let start = usize::try_from(span.start)
            .unwrap_or(usize::MAX)
            .min(self.source.len());
        let end = usize::try_from(span.end)
            .unwrap_or(usize::MAX)
            .min(self.source.len())
            .max(start);
        let (line, column) = self.line_col(start);
        SourceSpan {
            file: self.file.to_owned(),
            range: ByteRange::new(line, column, start, end),
        }
    }
}

/// Line-indexed `//` comments extracted from `File.comments`.
pub(crate) struct CommentTable {
    by_line: BTreeMap<u32, String>,
}

impl CommentTable {
    pub(crate) fn from_comments(
        comments: &[Comment],
        arena: &AstArena,
        lines: &LineIndex<'_>,
    ) -> Self {
        let mut by_line = BTreeMap::new();
        for comment in comments {
            let offset = usize::try_from(comment.span.start).unwrap_or(usize::MAX);
            if !lines.is_line_leading(offset) {
                continue;
            }
            let (line, _) = lines.line_col(offset);
            let raw = arena.str(comment.text);
            let after_slashes = raw.strip_prefix("//").unwrap_or(raw);
            let stripped = after_slashes
                .strip_prefix(' ')
                .unwrap_or(after_slashes)
                .trim_end();
            by_line.insert(line, stripped.to_owned());
        }
        Self { by_line }
    }

    /// Collects contiguous comment lines immediately above `target_line`.
    pub(crate) fn leading_docs(&self, target_line: u32) -> Vec<String> {
        let mut collected = Vec::new();
        let mut cursor = target_line.saturating_sub(1);
        while cursor > 0 {
            let Some(text) = self.by_line.get(&cursor) else {
                break;
            };
            collected.push(text.clone());
            cursor = cursor.saturating_sub(1);
        }
        collected.reverse();
        collected
    }
}
