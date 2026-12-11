//! sqlx keys migrations on their numeric prefix: two files sharing one make
//! `migrate!().run()` fail at startup, so versions must be unique.

use std::collections::HashMap;

#[test]
fn migration_versions_are_unique() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/migrations");
    let mut seen: HashMap<u64, String> = HashMap::new();
    for entry in std::fs::read_dir(dir).expect("migrations dir") {
        let name = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        let Some((version, _)) = name.split_once('_') else {
            continue;
        };
        let version: u64 = version.parse().expect("numeric migration prefix");
        if let Some(other) = seen.insert(version, name.clone()) {
            panic!("migration version {version} used by both {other} and {name}");
        }
    }
}
