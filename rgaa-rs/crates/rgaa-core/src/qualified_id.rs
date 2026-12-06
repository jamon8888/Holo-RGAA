//! Identifiant d'un élément dans un référentiel connu.

use std::{borrow::Cow, fmt, str::FromStr};

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

/// Préfixes reconnus. `rgesn` est réservé ; aucun critère RGESN n'est défini ici.
pub const KNOWN_REFERENTIALS: &[&str] = &["rgaa", "rgesn"];

/// Référence qualifiée, affichée sous la forme `referentiel:identifiant`.
///
/// Un identifiant sans préfixe est lu comme `rgaa:` : les identifiants historiques (`1.1.1`)
/// restent valides. Le préfixe est sensible à la casse et en minuscules (`RGAA:1.1.1` est
/// refusé comme préfixe inconnu).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QualifiedId {
    referential: String,
    id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QualifiedIdError {
    #[error("unknown referential prefix: {0}")]
    UnknownReferential(String),
    #[error("referential prefix is empty")]
    EmptyReferential,
    #[error("identifier is empty")]
    EmptyIdentifier,
    #[error("invalid character in qualified identifier")]
    InvalidCharacter,
}

impl QualifiedId {
    pub fn referential(&self) -> &str {
        &self.referential
    }
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Wire spelling used by legacy Finding outputs: bare for RGAA, qualified otherwise.
    #[must_use]
    pub fn finding_wire_id(&self) -> Cow<'_, str> {
        if self.referential == "rgaa" {
            Cow::Borrowed(&self.id)
        } else {
            Cow::Owned(self.to_string())
        }
    }
}

impl FromStr for QualifiedId {
    type Err = QualifiedIdError;

    /// Lit `referentiel:identifiant` ou, sans préfixe, un identifiant `rgaa:`.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (referential, id) = match value.split_once(':') {
            Some(("", _)) => return Err(QualifiedIdError::EmptyReferential),
            Some((referential, id)) => (referential, id),
            None => ("rgaa", value),
        };
        if id.is_empty() {
            return Err(QualifiedIdError::EmptyIdentifier);
        }
        if !KNOWN_REFERENTIALS.contains(&referential) {
            return Err(QualifiedIdError::UnknownReferential(referential.to_owned()));
        }
        // Safe identifiers use ASCII letters, digits, dots, underscores and hyphens only.
        if !referential.bytes().all(|b| b.is_ascii_alphanumeric())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(QualifiedIdError::InvalidCharacter);
        }
        Ok(Self {
            referential: referential.to_owned(),
            id: id.to_owned(),
        })
    }
}

impl fmt::Display for QualifiedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.referential, self.id)
    }
}

impl Serialize for QualifiedId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// Les erreurs de lecture serde sont des messages texte (`QualifiedIdError` via `Display`) ;
/// les variantes typées ne sont disponibles qu'avec `str::parse`.
impl<'de> Deserialize<'de> for QualifiedId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_and_serialization_are_canonical_and_ordered() {
        let cases = [
            ("1.1.1", "rgaa:1.1.1"),
            ("rgaa:1.1.1", "rgaa:1.1.1"),
            ("rgesn:2.1", "rgesn:2.1"),
        ];
        for (input, expected) in cases {
            let parsed: QualifiedId = input.parse().unwrap();
            assert_eq!(parsed.to_string(), expected);
            assert_eq!(
                serde_json::to_string(&parsed).unwrap(),
                format!("\"{expected}\"")
            );
        }
        let bare: QualifiedId = serde_json::from_str("\"1.1.1\"").unwrap();
        let qualified: QualifiedId = serde_json::from_str("\"rgaa:1.1.1\"").unwrap();
        assert_eq!(bare, qualified);
        assert_eq!(bare.cmp(&qualified), std::cmp::Ordering::Equal);
        assert!(bare < "rgesn:2.1".parse().unwrap());
    }

    #[test]
    fn invalid_references_have_typed_errors() {
        let cases = [
            (
                "unknown:1",
                QualifiedIdError::UnknownReferential("unknown".into()),
            ),
            ("", QualifiedIdError::EmptyIdentifier),
            (":1", QualifiedIdError::EmptyReferential),
            ("rgaa:bad/id", QualifiedIdError::InvalidCharacter),
            (
                "RGAA:1.1.1",
                QualifiedIdError::UnknownReferential("RGAA".into()),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(input.parse::<QualifiedId>(), Err(expected));
        }
    }
}
