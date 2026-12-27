//! The text of the licence pages that some projects publish as HTML: the shell shows text alone.

use anyhow::{Context, Result, bail};

/// The elements that start on a line of their own, and those that an empty line also separates.
const LINES: [&str; 6] = ["br", "dd", "dt", "li", "summary", "tr"];
const BLOCKS: [&str; 14] = [
    "blockquote",
    "body",
    "div",
    "dl",
    "h1",
    "h2",
    "h3",
    "h4",
    "hr",
    "ol",
    "p",
    "pre",
    "table",
    "ul",
];

/// The text of the page `html`, without its head. Fails for a character reference that it does
/// not know.
pub fn to_text(html: &str) -> Result<String> {
    let mut rest = html.split_once("</head>").map_or(html, |(_, body)| body);
    let mut page = Page::default();
    while let Some(start) = rest.find(['<', '&']) {
        page.write(&rest[..start]);
        rest = &rest[start..];
        if rest.starts_with('&') {
            let end = rest.find(';').context("a character reference has no end")?;
            page.write(character(&rest[1..end])?.encode_utf8(&mut [0; 4]));
            rest = &rest[end + 1..];
        } else if rest.starts_with("<!--") {
            let end = rest.find("-->").context("a comment has no end")?;
            rest = &rest[end + 3..];
        } else {
            let end = rest.find('>').context("a tag has no end")?;
            let tag = &rest[1..end];
            let (closes, name) = tag
                .strip_prefix('/')
                .map_or((false, tag), |name| (true, name));
            let name = name.split([' ', '\n', '/']).next().unwrap_or_default();
            if name.starts_with('!') || name.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                page.element(&name.to_ascii_lowercase(), closes);
            } else {
                // An address that the page has as it is: `<name@example.org>`.
                page.write(&rest[..=end]);
            }
            rest = &rest[end + 1..];
        }
    }
    page.write(rest);
    Ok(page.text.trim().to_owned() + "\n")
}

#[derive(Default)]
struct Page {
    text: String,
    /// Within `<pre>`, where spaces and line ends count.
    is_preformatted: bool,
}

impl Page {
    fn element(&mut self, name: &str, closes: bool) {
        if name == "pre" {
            self.is_preformatted = !closes;
        }
        if BLOCKS.contains(&name) {
            self.end_line();
            if !self.text.is_empty() && !self.text.ends_with("\n\n") {
                self.text.push('\n');
            }
        } else if LINES.contains(&name) && !closes {
            self.end_line();
        }
    }

    fn end_line(&mut self) {
        self.text.truncate(self.text.trim_end_matches(' ').len());
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    fn write(&mut self, text: &str) {
        if self.is_preformatted {
            self.text.push_str(text);
            return;
        }
        for character in text.chars() {
            if !character.is_ascii_whitespace() {
                self.text.push(character);
            } else if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                self.text.push(' ');
            }
        }
    }
}

fn character(reference: &str) -> Result<char> {
    if let Some(number) = reference.strip_prefix('#') {
        let number = number
            .strip_prefix('x')
            .map_or_else(|| number.parse(), |number| u32::from_str_radix(number, 16));
        return number
            .ok()
            .and_then(char::from_u32)
            .with_context(|| format!("&{reference}; is no character"));
    }
    Ok(match reference {
        "amp" => '&',
        "apos" => '\'',
        "copy" => '©',
        "gt" => '>',
        "ldquo" => '“',
        "lt" => '<',
        "nbsp" => '\u{a0}',
        "quot" => '"',
        "rdquo" => '”',
        _ => bail!("the character &{reference}; is not known"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_becomes_text() -> Result<()> {
        let html = "<!DOCTYPE html>\n<html><head><title>Not this</title></head>\n<body>\n\
            <!-- <p>nor this</p> -->\n<h1>Notices</h1>\n\
            <p>Some  code is\n   <a href=\"x\">free</a>.</p>\n\n<ul>\n  <li>One</li>\n  \
            <li>Two <b>&amp; three</b></li></ul>\
            <pre>\n  &#34;AS IS&#34;\n\n    &copy; Zo\u{eb} <zoe@example.org>\n</pre>\n</body></html>\n";
        assert_eq!(
            to_text(html)?,
            "Notices\n\nSome code is free.\n\nOne\nTwo & three\n\n\n  \"AS IS\"\n\n    \
             © Zo\u{eb} <zoe@example.org>\n"
        );
        Ok(())
    }

    #[test]
    fn what_is_not_known_is_refused() {
        for html in ["<p>&unheard;</p>", "&#xd800;", "a &", "a <p", "<!-- a"] {
            assert!(to_text(html).is_err(), "{html}");
        }
    }
}
