//! What the views are told, in the types of Qt.

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};

pub type Map = QMap<QMapPair_QString_QVariant>;
pub type List = QList<QVariant>;

pub fn text(text: &str) -> QVariant {
    QVariant::from(&QString::from(text))
}

/// A count or a place.
pub fn number(number: impl TryInto<i32>) -> QVariant {
    QVariant::from(&number.try_into().unwrap_or(i32::MAX))
}

pub fn list(items: impl Iterator<Item = QVariant>) -> QVariant {
    QVariant::from(&QList::from(items.collect::<Vec<_>>()))
}

pub fn map<const LENGTH: usize>(entries: [(&str, QVariant); LENGTH]) -> Map {
    let mut map = Map::default();
    for (key, value) in entries {
        map.insert(QString::from(key), value);
    }
    map
}
