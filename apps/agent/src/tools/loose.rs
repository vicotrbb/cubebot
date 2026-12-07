//! An edit whose old text is not in the file exactly: where it is once indentation and trailing
//! spaces are ignored, or else which lines come closest.

pub(super) enum Found {
    /// The file after the edit, and the first and last lines it replaced, from 1.
    Once(String, usize, usize),
    Many(usize),
    /// The most alike lines, numbered as read_file shows them.
    Near(String),
    Nothing,
}

/// A file line: where it starts and ends, line ending included, and its text without one.
struct Line<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

const NEAR_SHOWN: usize = 20;
/// shortcut: the closest-lines scan compares every window, so it is skipped above this many line
/// comparisons; index lines if hints on very large files turn out to matter.
const BUDGET: usize = 1_000_000;

pub(super) fn find(before: &str, old: &str, new: &str) -> Found {
    let file = lines(before);
    let wanted: Vec<&str> = old.lines().map(str::trim).collect();
    if wanted.iter().all(|line| line.is_empty()) || wanted.len() > file.len() {
        return Found::Nothing;
    }
    let starts: Vec<usize> = (0..=file.len() - wanted.len())
        .filter(|&at| {
            let window = &file[at..];
            wanted
                .iter()
                .zip(window)
                .all(|(want, line)| *want == line.text.trim())
        })
        .collect();
    match starts[..] {
        [at] => once(before, &file[at..at + wanted.len()], old, new, at),
        [] => near(&file, &wanted),
        _ => Found::Many(starts.len()),
    }
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut start = 0;
    text.split_inclusive('\n')
        .map(|piece| {
            let line = Line {
                start,
                end: start + piece.len(),
                text: piece.trim_end_matches(['\n', '\r']),
            };
            start = line.end;
            line
        })
        .collect()
}

fn once(before: &str, matched: &[Line], old: &str, new: &str, at: usize) -> Found {
    let last = &matched[matched.len() - 1];
    // Old text ending in a newline takes the last line's ending with it, as an exact match would.
    let end = if old.ends_with('\n') {
        last.end
    } else {
        last.start + last.text.len()
    };
    let after = format!(
        "{}{}{}",
        &before[..matched[0].start],
        reindent(old, matched, new),
        &before[end..]
    );
    Found::Once(after, at + 1, at + matched.len())
}

/// Shifts new text by however the first non-blank old line's indentation differs from the file's.
fn reindent(old: &str, matched: &[Line], new: &str) -> String {
    let indent = |text: &str| text[..text.len() - text.trim_start().len()].to_owned();
    let Some((had, has)) = old
        .lines()
        .zip(matched)
        .find(|(line, _)| !line.trim().is_empty())
        .map(|(line, file)| (indent(line), indent(file.text)))
    else {
        return new.into();
    };
    new.split_inclusive('\n')
        .map(|line| match line.strip_prefix(had.as_str()) {
            Some(rest) if !line.trim().is_empty() => format!("{has}{rest}"),
            _ => line.into(),
        })
        .collect()
}

fn near(file: &[Line], wanted: &[&str]) -> Found {
    if file.len() * wanted.len() > BUDGET {
        return Found::Nothing;
    }
    let score = |at: usize| -> f64 {
        let window = &file[at..];
        wanted
            .iter()
            .zip(window)
            .map(|(want, line)| alike(want, line.text.trim()))
            .sum()
    };
    let best = (0..=file.len() - wanted.len())
        .map(|at| (at, score(at)))
        .min_by(|a, b| b.1.total_cmp(&a.1));
    let Some((at, _)) = best.filter(|(_, score)| *score >= wanted.len() as f64 / 2.0) else {
        return Found::Nothing;
    };
    let shown = wanted.len().min(NEAR_SHOWN);
    let mut text: Vec<String> = file[at..at + shown]
        .iter()
        .zip(at + 1..)
        .map(|(line, number)| format!("{number}\t{}", line.text))
        .collect();
    if shown < wanted.len() {
        text.push(format!("[{} more lines]", wanted.len() - shown));
    }
    Found::Near(text.join("\n"))
}

/// How alike two lines are, from 0 to 1, by the bytes they share at the start and the end.
fn alike(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    2.0 * (head + tail) as f64 / (a.len() + b.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(before: &str, old: &str, new: &str) -> (String, usize, usize) {
        match find(before, old, new) {
            Found::Once(after, first, last) => (after, first, last),
            _ => panic!("no single loose match"),
        }
    }

    #[test]
    fn wrong_indentation_still_edits_and_new_text_takes_the_files_indentation() {
        let before = "def f():\n    if x:\n        return 1\n    return 2\n";
        let old = "if x:\n    return 1\n";
        let new = "if x:\n    return 3\n\n    log()\n";
        assert_eq!(
            applied(before, old, new),
            (
                "def f():\n    if x:\n        return 3\n\n        log()\n    return 2\n".into(),
                2,
                3
            )
        );
    }

    #[test]
    fn trailing_spaces_and_crlf_endings_are_ignored_and_kept_outside_the_match() {
        let before = "a  \r\nb\r\nc\r\n";
        assert_eq!(applied(before, "a\nb", "x").0, "x\r\nc\r\n");
        assert_eq!(
            applied("\tkeep\n\tgone\n\tend\n", "gone\n", "").0,
            "\tkeep\n\tend\n"
        );
    }

    #[test]
    fn several_loose_matches_are_counted_not_applied() {
        assert!(matches!(find("  a\n\ta\n", "a", "b"), Found::Many(2)));
        assert!(matches!(find("a\n", "  \n", "b"), Found::Nothing));
    }

    #[test]
    fn no_match_points_at_the_closest_lines_with_their_numbers() {
        let before = "fn one() {}\nfn two(a: u8, b: u8) {}\nfn three() {}\n";
        let Found::Near(lines) = find(before, "fn two(a: u8,b: u8) {}", "x") else {
            panic!("no closest lines");
        };
        assert_eq!(lines, "2\tfn two(a: u8, b: u8) {}");
        assert!(matches!(
            find(before, "nothing alike here", "x"),
            Found::Nothing
        ));
    }
}
