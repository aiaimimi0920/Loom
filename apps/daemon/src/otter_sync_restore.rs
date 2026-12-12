//! Select a single workflow under the archive lock without retaining every body.
use super::{history_path, ArchivedOtterWorkflow};
use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::{fmt, fs::File, io::BufReader, path::Path};

pub(super) fn find(root: &Path, id: &str) -> anyhow::Result<Option<ArchivedOtterWorkflow>> {
    let file = match File::open(history_path(root)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut de = serde_json::Deserializer::from_reader(BufReader::with_capacity(64 * 1024, file));
    let found = (&mut de).deserialize_struct("HistoryDocument", &["entries"], Document(id))?;
    de.end()?;
    Ok(found)
}

struct Document<'a>(&'a str);
struct Entries<'a>(&'a str);

// Keep HistoryDocument's default entries, duplicate rejection and positional form.
impl<'de> Visitor<'de> for Document<'_> {
    type Value = Option<ArchivedOtterWorkflow>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a workflow history document")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut entries = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == "entries" {
                if entries.is_some() {
                    return Err(M::Error::duplicate_field("entries"));
                }
                entries = Some(map.next_value_seed(Entries(self.0))?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(entries.flatten())
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        Ok(seq.next_element_seed(Entries(self.0))?.flatten())
    }
}

impl<'de> DeserializeSeed<'de> for Entries<'_> {
    type Value = Option<ArchivedOtterWorkflow>;

    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        de.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Entries<'_> {
    type Value = Option<ArchivedOtterWorkflow>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of archived workflows")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        let mut found = None;
        // First match wins, but even a malformed later row must prevent restore.
        while let Some(row) = seq.next_element::<ArchivedOtterWorkflow>()? {
            if found.is_none() && row.entry_id == self.0 {
                found = Some(row);
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::otter_sync::{load_history, save_history};
    use serde_json::json;
    use std::fs;

    #[test]
    fn failed_archive_replace_preserves_the_destination_and_retires_staging() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = history_path(root);
        fs::create_dir_all(&path).unwrap();
        let marker = path.join("existing");
        fs::write(&marker, b"preserve").unwrap();
        assert!(save_history(root, &Default::default(), &mut None).is_err());
        assert_eq!(fs::read(marker).unwrap(), b"preserve");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn single_restore_matches_the_full_reader_and_checks_the_tail() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = history_path(root);
        assert!(find(root, "a").unwrap().is_none());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let a = json!({"entryId":"a","workflowId":"w","name":"first","data":"body\n".repeat(24000),"archivedAtMs":1});
        let b = json!(["b", "wb", "second", null, "other", ["tag"], 2]);
        let later = json!({"entryId":"a","workflowId":"w","name":"later","data":"duplicate","archivedAtMs":3});
        for doc in [
            json!({}),
            json!([[]]),
            json!([[a, b]]),
            json!({"extra":true,"entries":[a,b,later]}),
        ] {
            fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
            let full = load_history(root).unwrap();
            for id in ["a", "b", "absent"] {
                let expected = full.entries.iter().find(|row| row.entry_id == id);
                assert_eq!(
                    serde_json::to_value(find(root, id).unwrap()).unwrap(),
                    serde_json::to_value(expected).unwrap()
                );
            }
            save_history(root, &full, &mut None).unwrap();
            let mut expected = serde_json::to_vec_pretty(&full).unwrap();
            expected.push(b'\n');
            assert_eq!(fs::read(&path).unwrap(), expected);
        }
        for bad in [
            format!(r#"{{"entries":[{a},{{}}]}}"#),
            format!(r#"{{"entries":[{a}],"entries":[]}}"#),
            format!(r#"{{"entries":[{a}]}} null"#),
            format!(r#"{{"entries":[{a}]"#),
            format!(r#"[[{a}],[]]"#),
        ] {
            fs::write(&path, bad).unwrap();
            assert!(load_history(root).is_err());
            assert!(find(root, "a").is_err());
        }
    }
}
