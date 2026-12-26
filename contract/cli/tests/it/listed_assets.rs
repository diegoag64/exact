//! The files that `assets` in `app.json` lists for the app's modules.
use contract::Manifest;
use std::fs;

#[test]
fn a_listed_file_or_folder_is_there_on_every_host() {
    let dir = std::env::temp_dir().join(format!("contract-listed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("assets/words/nl")).unwrap();
    for file in [
        "one.json",
        "words/en.wav",
        "words/nl/een.wav",
        "words/.note",
    ] {
        fs::write(dir.join("assets").join(file), "data").unwrap();
    }
    fs::write(dir.join("note.txt"), "outside").unwrap();
    let list = |assets: &str| {
        let json = format!(r#"{{"app":{{"id":"test.listed","name":"Listed"}},"assets":{assets}}}"#);
        fs::write(dir.join("app.json"), json).unwrap();
        let manifest = Manifest::read(&dir)?;
        let listed = manifest.assets(&dir);
        for host in ["web", "ios", "macos", "android", "linux", "windows"] {
            assert_eq!(manifest.check_files(&dir, host).err(), listed.clone().err());
        }
        listed.map(Vec::from_iter)
    };
    assert_eq!(
        list(r#"["assets/words", "assets/one.json", "assets/words/en.wav"]"#).unwrap(),
        [
            "assets/one.json",
            "assets/words/en.wav",
            "assets/words/nl/een.wav"
        ]
    );
    assert_eq!(list(r#"["assets"]"#).unwrap().len(), 3);
    let missing = list(r#"["assets/words/fr.wav"]"#).unwrap_err();
    for part in ["app.json", "`assets`", "assets/words/fr.wav"] {
        assert!(missing.contains(part), "{missing}");
    }
    for outside in [
        "note.txt",
        "/assets/one.json",
        "assets/../note.txt",
        "assets//one.json",
    ] {
        let why = list(&format!("[{outside:?}]")).unwrap_err();
        assert!(!why.contains("cannot be read"), "{why}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("note.txt"), dir.join("assets/words/link")).unwrap();
        let why = list(r#"["assets/words"]"#).unwrap_err();
        assert!(why.contains("link"), "{why}");
    }
    fs::remove_dir_all(dir).unwrap();
}
