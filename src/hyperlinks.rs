//! OSC 8 hyperlinks: visible labels whose target URL is not part of the pane text.

use crate::hints::display_width;
use crate::model::{MatchSpan, PickerAction, VisibleViewport};

const HYPERLINK_PATTERN: &str = "hyperlink";
const CONTINUATION_PATTERN: &str = "hyperlink-continuation";

/// Label bytes on one frame row that point at `url`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FrameLink {
    row: usize,
    start: usize,
    end: usize,
    url: String,
}

/// Visible pane text and its hyperlinks, taken from the same rendered screen.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PaneFrame {
    rows: Vec<String>,
    links: Vec<FrameLink>,
}

impl PaneFrame {
    /// Parses a full ANSI frame, which positions text with CUP and marks links with OSC 8.
    pub fn parse(ansi: &str) -> Self {
        let mut frame = Self::default();
        let mut row = 0;
        let mut url = String::new();
        let mut rest = ansi;

        while let Some(ch) = rest.chars().next() {
            if let Some(csi) = rest.strip_prefix("\x1b[") {
                let Some(end) = csi.find(|c: char| ('@'..='~').contains(&c)) else {
                    break;
                };
                if csi[end..].starts_with('H') {
                    let mut params = csi[..end].split(';').map(|p| p.parse().unwrap_or(1));
                    row = params.next().unwrap_or(1).max(1) - 1;
                    let col: usize = params.next().unwrap_or(1).max(1) - 1;
                    frame.pad_row(row, col);
                }
                rest = &csi[end + 1..];
            } else if let Some(osc) = rest.strip_prefix("\x1b]") {
                let Some(end) = osc.find(['\x1b', '\x07']) else {
                    break;
                };
                if let Some((_, uri)) = osc[..end]
                    .strip_prefix("8;")
                    .and_then(|link| link.split_once(';'))
                {
                    url = uri.to_string();
                }
                rest = osc[end..].strip_prefix("\x1b\\").unwrap_or(&osc[end + 1..]);
            } else {
                rest = &rest[ch.len_utf8()..];
                if !ch.is_control() {
                    frame.push(row, ch, &url);
                }
            }
        }

        frame.trim();
        frame
    }

    /// Keeps the bottom `count` rows, like Herdr's line-limited `pane.read`.
    pub fn last_rows(mut self, count: usize) -> Self {
        let skipped = self.rows.len().saturating_sub(count);
        self.rows.drain(..skipped);
        self.links.retain_mut(|link| {
            let visible = link.row >= skipped;
            link.row = link.row.saturating_sub(skipped);
            visible
        });
        self
    }

    pub fn rows(&self) -> &[String] {
        &self.rows
    }

    /// Maps links onto logical lines. A link that repeats on the next row is one wrapped link.
    pub fn link_spans(&self, viewport: &VisibleViewport) -> Vec<MatchSpan> {
        self.links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let segment = viewport
                    .segments
                    .iter()
                    .find(|segment| segment.row == link.row)?;
                let earlier = &self.links[..index];
                let on_row = |row: usize| {
                    earlier
                        .iter()
                        .any(|other| other.row == row && other.url == link.url)
                };
                let continues = link.row > 0 && on_row(link.row - 1) && !on_row(link.row);
                Some(MatchSpan {
                    line: segment.logical_line,
                    start: segment.logical_start + link.start,
                    end: segment.logical_start + link.end,
                    text: link.url.clone(),
                    pattern: if continues {
                        CONTINUATION_PATTERN
                    } else {
                        HYPERLINK_PATTERN
                    }
                    .to_string(),
                    priority: 0,
                })
            })
            .collect()
    }

    fn pad_row(&mut self, row: usize, col: usize) {
        if self.rows.len() <= row {
            self.rows.resize(row + 1, String::new());
        }
        let text = &mut self.rows[row];
        let missing = col.saturating_sub(display_width(text));
        text.extend(std::iter::repeat_n(' ', missing));
    }

    fn push(&mut self, row: usize, ch: char, url: &str) {
        self.pad_row(row, 0);
        let start = self.rows[row].len();
        self.rows[row].push(ch);
        if url.is_empty() {
            return;
        }
        let end = self.rows[row].len();
        match self.links.last_mut() {
            Some(last) if last.row == row && last.end == start && last.url == url => last.end = end,
            _ => self.links.push(FrameLink {
                row,
                start,
                end,
                url: url.to_string(),
            }),
        }
    }

    /// Drops the frame's blank padding, and blanks at the edges of link labels.
    fn trim(&mut self) {
        for row in &mut self.rows {
            row.truncate(row.trim_end().len());
        }
        while self.rows.last().is_some_and(String::is_empty) {
            self.rows.pop();
        }
        let rows = &self.rows;
        self.links.retain_mut(|link| {
            let Some(row) = rows.get(link.row) else {
                return false;
            };
            link.end = link.end.min(row.len());
            let Some(label) = row.get(link.start..link.end) else {
                return false;
            };
            link.start += label.len() - label.trim_start().len();
            link.end -= label.len() - label.trim_end().len();
            link.start < link.end
        });
    }
}

/// Whether this span is a later row of a wrapped link, so it finishes the hint begun above it.
pub fn is_continuation(span: &MatchSpan) -> bool {
    span.pattern == CONTINUATION_PATTERN
}

/// Adds the links usable by `action`, which replace the text matches they overlap.
pub fn merge_hyperlinks(
    mut matches: Vec<MatchSpan>,
    hyperlinks: &[MatchSpan],
    action: PickerAction,
) -> Vec<MatchSpan> {
    let usable = hyperlinks.iter().filter(|link| {
        let url = link.text.to_ascii_lowercase();
        let is_file = url.starts_with("file://");
        match action {
            // Tools such as `ls` and `rg` link paths to file:// URLs; copy those as paths.
            PickerAction::Copy => !is_file,
            PickerAction::OpenUrl => {
                is_file || url.starts_with("http://") || url.starts_with("https://")
            }
        }
    });
    for link in usable {
        matches.retain(|span| is_hyperlink(span) || !span.overlaps(link));
        matches.push(link.clone());
    }
    matches.sort_by_key(|span| (span.line, span.start, span.end));
    matches
}

fn is_hyperlink(span: &MatchSpan) -> bool {
    span.pattern == HYPERLINK_PATTERN || is_continuation(span)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patterns::find_matches;
    use crate::viewport::map_visible_viewport;

    const URL: &str = "https://example.com/full/path?a=1#frag";

    fn link(url: &str, label: &str) -> String {
        format!("\x1b]8;;{url}\x1b\\{label}\x1b]8;;\x1b\\")
    }

    fn viewport(frame: &PaneFrame, width: u16) -> VisibleViewport {
        let mut viewport = map_visible_viewport(frame.rows().to_vec(), width, 10);
        viewport.hyperlinks = frame.link_spans(&viewport);
        viewport
    }

    fn plucked(viewport: &VisibleViewport, action: PickerAction) -> Vec<String> {
        let matches = find_matches(&viewport.logical_lines, &[]);
        merge_hyperlinks(matches, &viewport.hyperlinks, action)
            .into_iter()
            .map(|span| span.text)
            .collect()
    }

    #[test]
    fn parses_text_and_labels_from_a_positioned_frame() {
        let frame = PaneFrame::parse(&format!(
            "\x1b[?2026h\x1b[0m\x1b[1;1Hsee {}   \x1b[3;5H界\x1b[3;7Hx  \x1b[4;1H   \x1b[0m\x1b[6 q",
            link(URL, "\x1b[4mthe docs\x1b[0m"),
        ));

        assert_eq!(frame.rows(), ["see the docs", "", "    界x"]);
        assert_eq!(
            frame.links,
            [FrameLink {
                row: 0,
                start: 4,
                end: 12,
                url: URL.into()
            }]
        );
    }

    #[test]
    fn wide_label_split_by_cursor_moves_is_one_link() {
        let frame = PaneFrame::parse(&format!(
            "\x1b[1;1H\x1b]8;;{URL}\x1b\\リ\x1b[1;3Hン\x1b[1;5H \x1b]8;;\x1b\\"
        ));

        assert_eq!(frame.links.len(), 1);
        assert_eq!(frame.links[0].end, "リン".len());
    }

    #[test]
    fn last_rows_keeps_links_aligned_with_text() {
        let frame = PaneFrame::parse(&format!(
            "\x1b[1;1H{}\x1b[2;1Hb\x1b[3;1H{}",
            link("https://gone.test", "a"),
            link(URL, "c")
        ))
        .last_rows(2);

        assert_eq!(frame.rows(), ["b", "c"]);
        assert_eq!(frame.links.len(), 1);
        assert_eq!((frame.links[0].row, frame.links[0].url.as_str()), (1, URL));
    }

    #[test]
    fn wrapped_link_continues_only_from_the_row_above() {
        let frame = PaneFrame::parse(&format!(
            "\x1b[1;1Hsee {first}\x1b[2;3H{second} and {second}\x1b[4;1H{first}",
            first = link(URL, "first half"),
            second = link(URL, "second"),
        ));
        let spans = viewport(&frame, 40).hyperlinks;

        assert_eq!(
            spans.iter().map(is_continuation).collect::<Vec<_>>(),
            [false, true, false, false]
        );
        assert!(spans.iter().all(|span| span.text == URL));
    }

    #[test]
    fn links_map_onto_joined_full_width_rows() {
        let frame = PaneFrame::parse(&format!("\x1b[1;1Habcdefgh\x1b[2;1Hij {}", link(URL, "k")));
        let spans = viewport(&frame, 8).hyperlinks;

        assert_eq!((spans[0].line, spans[0].start, spans[0].end), (0, 11, 12));
    }

    #[test]
    fn link_replaces_overlapping_text_matches_only() {
        let frame = PaneFrame::parse(&format!(
            "\x1b[1;1H/tmp/a {} 1a63023f",
            link(URL, "https://example.com/full")
        ));

        assert_eq!(
            plucked(&viewport(&frame, 80), PickerAction::Copy),
            ["/tmp/a", URL, "1a63023f"]
        );
    }

    #[test]
    fn file_links_open_but_copy_as_paths() {
        let frame = PaneFrame::parse(&format!(
            "\x1b[1;1H{}",
            link("file:///w/src/a.rs", "src/a.rs")
        ));
        let viewport = viewport(&frame, 80);

        assert_eq!(plucked(&viewport, PickerAction::Copy), ["src/a.rs"]);
        assert_eq!(
            plucked(&viewport, PickerAction::OpenUrl),
            ["file:///w/src/a.rs"]
        );
    }
}
