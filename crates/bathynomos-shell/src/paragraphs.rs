//! The paragraphs of a text file written for a terminal, such as a licence, to show
//! on a page as wide as it wants (`docs/design/content.md`, "About").

/// The longest line of a paragraph that was cut to fit a page is at least this long.
const CUT_LINE: usize = 50;

/// How many characters a paragraph holds before the next line starts another: the view
/// makes a paragraph at once, however little of it shows.
const LONGEST: usize = 4000;

/// What starts each line of a text kept in a comment.
const COMMENTS: [&str; 2] = ["//", "#"];

/// What starts an item of a list, such as that of the authors.
const MARKS: [&str; 9] = [
    "Copyright",
    "COPYRIGHT",
    "SPDX-",
    "(c)",
    "(C)",
    "©",
    "- ",
    "* ",
    "• ",
];

/// The paragraphs of `text`. Lines that were cut are whole again; those of a list, a
/// rule or an author stay apart.
pub fn paragraphs(text: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().chain([""]) {
        let line = line.trim_end().trim_start_matches('\u{c}');
        if !line.is_empty() && !COMMENTS.contains(&line.trim_start()) {
            lines.push(line);
        } else if !lines.is_empty() {
            join(&uncommented(&lines), &mut paragraphs);
            lines.clear();
        }
    }
    paragraphs
}

/// The lines without the start of a comment that all of them have.
fn uncommented<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    for comment in COMMENTS {
        let bare: Option<Vec<_>> = lines
            .iter()
            .map(|line| line.trim_start().strip_prefix(comment))
            .collect();
        if let Some(bare) = bare {
            return bare;
        }
    }
    lines.to_vec()
}

/// Adds the lines of a paragraph, each one that was cut joined to its rest.
fn join(lines: &[&str], paragraphs: &mut Vec<String>) {
    let longest = lines.iter().map(|line| length(line)).max();
    let longest = longest.unwrap_or_default().max(CUT_LINE);
    let mut paragraph = String::new();
    let mut before: Option<&str> = None;
    for &line in lines {
        if let Some(before) = before {
            if continues(before, line, longest) {
                paragraph.push(' ');
            } else if paragraph.len() > LONGEST {
                paragraphs.push(std::mem::take(&mut paragraph));
            } else {
                paragraph.push('\n');
            }
        }
        paragraph.push_str(line.trim_start());
        before = Some(line);
    }
    paragraphs.push(paragraph);
}

/// Whether `line` is the rest of `before`: its first word did not fit after it, in a
/// paragraph as wide as `longest`, or it goes on with the sentence.
fn continues(before: &str, line: &str, longest: usize) -> bool {
    if stands_alone(before) || stands_alone(line) || starts_item(before, line) {
        return false;
    }
    let word = first_word(line);
    let is_full = length(before) + 1 + length(word) > longest;
    let goes_on = word.starts_with(char::is_lowercase) && length(before) >= CUT_LINE;
    is_full || goes_on
}

fn first_word(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}

fn length(text: &str) -> usize {
    text.chars().count()
}

/// Whether `line` is a rule, or names an author by their address.
fn stands_alone(line: &str) -> bool {
    !line.contains(char::is_alphanumeric) || line.ends_with('>') && line.contains('@')
}

/// Whether `line`, after `before`, starts an item of a list, such as that of the authors
/// or of the conditions.
fn starts_item(before: &str, line: &str) -> bool {
    let line = line.trim_start();
    let is_marked = MARKS.iter().any(|mark| line.starts_with(mark));
    // A number may also be that of a section, which the sentence before names.
    let ends = [".", ":", ";", ",", " and", " or"]
        .iter()
        .any(|end| before.ends_with(end));
    let are_fields = [before, line]
        .iter()
        .all(|line| first_word(line).ends_with(':'));
    is_marked || are_fields || ends && is_numbered(line)
}

/// Whether `line` starts with the number of an item, such as "2." or "(b)".
fn is_numbered(line: &str) -> bool {
    let word = first_word(line);
    word.strip_suffix(['.', ')'])
        .map(|number| number.trim_start_matches('('))
        .is_some_and(|number| {
            (1..=2).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
                || number.len() == 1 && number.bytes().all(|byte| byte.is_ascii_lowercase())
        })
}

#[cfg(test)]
mod tests {
    use super::paragraphs;

    #[test]
    fn lines_cut_for_a_terminal_are_whole_again() {
        let text = "\u{feff}                 The MIT License\n\n\
            Copyright (c) 2019 The First Author of This Library <first@example.org>\n\
            Copyright (c) 2021 The Second Author\n\r\n\
            Permission is hereby granted, free of charge, to any person obtaining a\n\
            copy of this software, subject to the following conditions:\n\
            \x20 - The first is long enough to be cut before the end of its line, and it\n\
            \x20   goes on.\n\
            \x20 - The second.\n\n\n";
        assert_eq!(
            paragraphs(text),
            [
                "The MIT License",
                "Copyright (c) 2019 The First Author of This Library <first@example.org>\n\
                 Copyright (c) 2021 The Second Author",
                "Permission is hereby granted, free of charge, to any person obtaining a \
                 copy of this software, subject to the following conditions:\n\
                 - The first is long enough to be cut before the end of its line, and it \
                 goes on.\n\
                 - The second.",
            ]
        );
    }

    #[test]
    fn lines_of_any_width_are_whole_again() {
        let narrow = "Permission is hereby granted, free of charge, to any\n\
            person obtaining a copy of this software and associated\n\
            documentation files (the \"Software\"), to deal in the\n\
            Software without restriction, including without\n\
            limitation the rights to use, copy, modify, merge,\n\
            publish, distribute.";
        assert_eq!(paragraphs(narrow), [narrow.replace('\n', " ")]);
    }

    #[test]
    fn a_text_in_a_comment_loses_its_marks() {
        let text = "// The filter is under the Boost Software License 1.0; the port of it to\n\
            // slang is made from this file.\n\
            //\n\
            // Another paragraph.\n";
        assert_eq!(
            paragraphs(text),
            [
                "The filter is under the Boost Software License 1.0; the port of it to \
                 slang is made from this file.",
                "Another paragraph.",
            ]
        );
    }

    #[test]
    fn rules_authors_and_conditions_stay_apart() {
        for text in [
            "Mozilla Public License, version 2.0, whose text is this\n==================",
            "The First Author of This Library <first@example.org>\n\
             The Second Author of This Library <second@example.org>",
            "2. Redistributions in binary form must reproduce the notice above.\n\
             3. Neither the name of its author nor those of others may be used.",
            "File: a-firmware-with-a-name-that-is-as-long-as-this-one.bin\n\
             Version: 2026-10-27",
        ] {
            assert_eq!(paragraphs(text), [text]);
        }
        let section = "The licensor may publish other versions of this licence, as in Section\n\
            10. Each version has a number of its own, which tells it from others.";
        assert_eq!(paragraphs(section), [section.replace('\n', " ")]);
    }

    #[test]
    fn a_paragraph_without_end_is_in_pieces() {
        let line = "A line that is not cut.";
        let text = [line; 1000].join("\n");
        let paragraphs = paragraphs(&text);
        assert!(paragraphs.iter().all(|piece| piece.len() < 5000));
        assert_eq!(paragraphs.join("\n"), text);
    }
}
