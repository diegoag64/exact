use super::verification;
use std::collections::BTreeMap;

/// Every digest that a verification file gives for an artifact, as Gradle reads it.
fn digests(xml: &str) -> BTreeMap<(String, String), Vec<String>> {
    let doc = roxmltree::Document::parse(xml).unwrap();
    let mut found = BTreeMap::<_, Vec<_>>::new();
    for artifact in doc.descendants().filter(|n| n.has_tag_name("artifact")) {
        let component = artifact.parent().unwrap();
        let [name, version] = ["name", "version"].map(|a| component.attribute(a).unwrap());
        let digest = artifact.children().find(|n| n.has_tag_name("sha256"));
        found
            .entry((
                format!("{name}:{version}"),
                artifact.attribute("name").unwrap().into(),
            ))
            .or_default()
            .push(digest.unwrap().attribute("value").unwrap().into());
    }
    found
}

#[test]
fn the_sdk_adds_missing_artifacts_and_never_replaces_a_known_checksum() {
    // The package knows only the metadata of ViewModel 2.5.1 and all of Core 1.9.0.
    // A lock never lists the parent POM of a library.
    let sdk = r#"<verification-metadata xmlns="https://schema.gradle.org/dependency-verification">
    <configuration><verify-metadata>true</verify-metadata></configuration>
    <components>
      <component group="androidx.core" name="core" version="1.9.0">
        <artifact name="core-1.9.0.aar"><sha256 value="changed"/></artifact>
      </component>
      <component group="androidx.lifecycle" name="lifecycle-viewmodel" version="2.5.1">
        <artifact name="lifecycle-viewmodel-2.5.1.aar"><sha256 value="binary"/></artifact>
        <artifact name="lifecycle-viewmodel-2.5.1.module"><sha256 value="changed"/></artifact>
      </component>
      <component group="com.google.errorprone" name="error_prone_parent" version="2.47.0">
        <artifact name="error_prone_parent-2.47.0.pom"><sha256 value="parent"/></artifact>
      </component>
    </components></verification-metadata>"#;
    let mut expected = digests(super::REVIEWED);
    for (component, artifact, digest) in [
        (
            "lifecycle-viewmodel:2.5.1",
            "lifecycle-viewmodel-2.5.1.aar",
            "binary",
        ),
        (
            "error_prone_parent:2.47.0",
            "error_prone_parent-2.47.0.pom",
            "parent",
        ),
    ] {
        let added = expected.insert((component.into(), artifact.into()), vec![digest.into()]);
        assert_eq!(added, None);
    }
    assert_eq!(digests(&verification(sdk).unwrap()), expected);
}
