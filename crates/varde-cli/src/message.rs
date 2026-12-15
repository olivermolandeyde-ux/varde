// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A user-facing message in both languages (V13, D179).

use varde_syntax::Lang;

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub english: String,
    pub norwegian: String,
}

impl Message {
    pub fn text(&self, lang: Lang) -> String {
        match lang {
            Lang::English => self.english.clone(),
            Lang::Norwegian => self.norwegian.clone(),
        }
    }
}

/// A message from its English and Norwegian text.
pub fn message(english: impl Into<String>, norwegian: impl Into<String>) -> Message {
    Message {
        english: english.into(),
        norwegian: norwegian.into(),
    }
}

/// A message that is the same in both languages (an operating system error
/// with a path, for example).
pub fn plain(text: impl Into<String>) -> Message {
    let text = text.into();
    Message {
        english: text.clone(),
        norwegian: text,
    }
}
