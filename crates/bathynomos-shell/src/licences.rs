//! What the console is made of and the texts of its licences, which About shows
//! (`docs/design/content.md`, "About").

use std::io;
use std::path::Path;

use bathynomos_components::Component;
use cxx_qt_lib::{QList, QString, QStringList, QVariant};

use crate::controller::string_list;
use crate::first_boot_view::{map, variants};
use crate::paragraphs::paragraphs;

/// Between two texts of a component.
const END_OF_TEXT: &str = "";

pub fn components(list: &Path) -> io::Result<Vec<Component>> {
    bathynomos_components::read(list)
}

/// The paragraphs of the texts of `component`, whose files are in `directory`, each text
/// once.
pub fn text(component: &Component, directory: &Path) -> io::Result<Vec<String>> {
    let texts = component.read_texts(directory)?;
    Ok(paragraphs_of(&texts))
}

fn paragraphs_of(files: &[String]) -> Vec<String> {
    let mut texts: Vec<Vec<String>> = Vec::new();
    for file in files {
        let text = paragraphs(file);
        if !text.is_empty() && !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts.join(&END_OF_TEXT.to_owned())
}

/// `{ name, licences }` for each of `components`.
pub(crate) fn list(components: &[Component]) -> QList<QVariant> {
    variants(components.iter().map(|component| {
        let name = QString::from(component.name.as_str());
        let licences: QStringList = string_list(component.licenses.iter().map(String::as_str));
        map([
            ("name", QVariant::from(&name)),
            ("licences", QVariant::from(&licences)),
        ])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_shows_once() {
        let texts = ["One\n\nTwo\n", "Three", "One\n\n\nTwo", " \n"].map(str::to_owned);
        assert_eq!(paragraphs_of(&texts), ["One", "Two", END_OF_TEXT, "Three"]);
    }
}
