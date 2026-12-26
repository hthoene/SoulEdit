//! The brushes that are saved for everybody.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use soulkit::records::Record;

use super::Preset;

/// Brushes by their names, in one file that does not exist before the first one is saved.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SharedPresets(pub BTreeMap<String, Preset>);

impl Record for SharedPresets {
    fn read(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    fn write(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use soulkit::records::OneRecord;

    use super::*;

    #[test]
    fn brushes_of_earlier_and_later_versions_are_read_and_kept() {
        let file = soulkit::testing::folder("shared-presets").join("brushes.json");
        // As version 0.2.0 has written it, and with a field nobody knows yet.
        let saved = r#"{"a":{"brush":"set","line":"cube 1 stone","mask":"dirt","source-mask":null,
            "transform":null,"trace-mask":null,"range":40,"target":"side","target-offset":0,
            "scroll":"none","preview":"none","secondary":null,"is-secondary-set":false,
            "saved-ms":5,"later":1}}"#;
        std::fs::write(&file, saved).unwrap();
        let (shared, problem) = OneRecord::<SharedPresets>::open(&file);
        assert_eq!(problem, None);
        let preset = shared.get().0["a"].clone();
        assert_eq!(
            (&*preset.binding.line, preset.saved_ms),
            ("cube 1 stone", 5)
        );

        let insert = |all: &mut SharedPresets| all.0.insert("b".to_owned(), Preset::default());
        assert!(shared.change_now(insert).unwrap().is_none());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(r#""later":1"#), "{text}");
        let (shared, problem) = OneRecord::<SharedPresets>::open(&file);
        assert_eq!((shared.get().0.len(), problem), (2, None));
    }
}
