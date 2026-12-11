use glob::{glob_with, MatchOptions};
use std::fs;
use std::path::{Path, PathBuf};

fn options(case_sensitive: bool, require_literal_leading_dot: bool) -> MatchOptions {
    MatchOptions {
        case_sensitive,
        require_literal_separator: true,
        require_literal_leading_dot,
    }
}

fn matches(pattern: &Path, options: MatchOptions) -> Vec<PathBuf> {
    let mut paths = glob_with(pattern.to_str().unwrap(), options)
        .unwrap()
        .map(|result| result.unwrap())
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

fn canonical_set_matches(pattern: &Path, options: MatchOptions, expected: &[PathBuf]) {
    let actual = matches(pattern, options);
    let mut actual = actual
        .iter()
        .map(|path| fs::canonicalize(path).unwrap())
        .collect::<Vec<_>>();
    let mut expected = expected
        .iter()
        .map(|path| fs::canonicalize(path).unwrap())
        .collect::<Vec<_>>();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

#[test]
fn insensitive_literals_match_case_variants_and_controls() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().to_path_buf();
    fs::create_dir_all(root.join("MixedParent")).unwrap();
    fs::write(root.join("test_file"), b"lowercase").unwrap();
    fs::write(root.join("MixedParent/test_file"), b"nested").unwrap();
    fs::write(root.join(".hidden"), b"hidden").unwrap();
    let upper = root.join("Test_File");
    let has_distinct_variant = if upper.exists() {
        fs::read(&upper).unwrap() != fs::read(root.join("test_file")).unwrap()
    } else {
        fs::write(&upper, b"uppercase").unwrap();
        true
    };

    let lower = root.join("test_file");
    if has_distinct_variant {
        assert_eq!(
            matches(&lower, options(false, true)),
            vec![root.join("Test_File"), root.join("test_file")]
        );
        assert_eq!(
            matches(&root.join("TEST_FILE"), options(false, true)),
            vec![root.join("Test_File"), root.join("test_file")]
        );
    } else {
        #[cfg(windows)]
        assert_eq!(matches(&lower, options(false, true)), vec![lower.clone()]);
        assert_eq!(
            matches(&root.join("TEST_FILE"), options(false, true)),
            vec![root.join("test_file")]
        );
    }
    assert_eq!(
        matches(&lower, options(true, true)),
        vec![root.join("test_file")]
    );
    assert_eq!(
        matches(&root.join("mixedparent/test_file"), options(false, true)),
        vec![root.join("MixedParent/test_file")]
    );
    assert_eq!(matches(&root.join("*_file"), options(false, true)), {
        let mut expected = vec![root.join("test_file")];
        if has_distinct_variant {
            expected.push(root.join("Test_File"));
        }
        expected.sort();
        expected
    });
    assert_eq!(
        matches(&root.join("missing_file"), options(false, true)),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        matches(&root.join("test_file/child"), options(false, true)),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        matches(&root.join(".hidden"), options(false, true)),
        vec![root.join(".hidden")]
    );
    assert_eq!(
        matches(&root.join(".hidden"), options(false, false)),
        vec![root.join(".hidden")]
    );
    assert_eq!(
        matches(&root.join("*hidden"), options(false, true)),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        matches(&root.join("*hidden"), options(false, false)),
        vec![root.join(".hidden")]
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = root.join("MixedParent/Broken_Link");
        symlink("missing-target", &link).unwrap();
        assert_eq!(
            matches(&root.join("mixedparent/broken_link"), options(false, true)),
            vec![link]
        );
    }
    let mut physical_variants = vec![lower.clone()];
    if has_distinct_variant {
        physical_variants.push(upper);
    }
    canonical_set_matches(
        &root.join("./test_file"),
        options(false, true),
        &physical_variants,
    );
    canonical_set_matches(
        &root.join("MixedParent/../test_file"),
        options(false, true),
        &physical_variants,
    );
    let repeated_separator = PathBuf::from(format!("{}//test_file", root.display()));
    canonical_set_matches(
        &repeated_separator,
        options(false, true),
        &physical_variants,
    );
    #[cfg(unix)]
    assert_eq!(
        matches(Path::new("/"), options(false, true)),
        vec![PathBuf::from("/")]
    );
}

#[cfg(unix)]
#[test]
fn insensitive_root_literal_returns_root() {
    assert_eq!(
        matches(Path::new("/"), options(false, true)),
        vec![PathBuf::from("/")]
    );
}

#[cfg(unix)]
#[test]
fn insensitive_literal_uses_direct_lookup_when_directory_cannot_be_listed() {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;

    struct RestorePermissions<'a>(&'a Path, fs::Permissions);
    impl Drop for RestorePermissions<'_> {
        fn drop(&mut self) {
            let _ = fs::set_permissions(self.0, self.1.clone());
        }
    }

    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let search_only = root.join("MixedParent");
    fs::create_dir(&search_only).unwrap();
    let known = search_only.join("known_file");
    fs::write(&known, b"known").unwrap();
    let original_permissions = fs::metadata(&search_only).unwrap().permissions();
    let original_mode = original_permissions.mode();
    let literal = root.join("mixedparent/known_file");
    let wildcard = root.join("mixedparent/*");
    let missing = root.join("mixedparent/missing_file");
    let literal = literal.to_str().unwrap().to_owned();
    let wildcard = wildcard.to_str().unwrap().to_owned();
    let missing = missing.to_str().unwrap().to_owned();

    let restore = RestorePermissions(&search_only, original_permissions);
    fs::set_permissions(&search_only, fs::Permissions::from_mode(0o111)).unwrap();
    match fs::read_dir(&search_only) {
        Ok(_) => return,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {}
        Err(error) => panic!("unexpected error reading search-only directory: {error}"),
    }
    let stat_succeeds = fs::metadata(&known).is_ok();

    let literal_result =
        glob_with(&literal, options(false, true)).map(|paths| paths.collect::<Vec<_>>());
    let wildcard_result =
        glob_with(&wildcard, options(false, true)).map(|paths| paths.collect::<Vec<_>>());
    let missing_result =
        glob_with(&missing, options(false, true)).map(|paths| paths.collect::<Vec<_>>());
    drop(restore);

    assert_eq!(
        fs::metadata(&search_only).unwrap().permissions().mode(),
        original_mode
    );
    assert!(stat_succeeds);
    let literal_paths = literal_result.unwrap();
    assert_eq!(literal_paths.len(), 1);
    assert_eq!(literal_paths[0].as_ref().unwrap(), &known);

    for result in [wildcard_result, missing_result] {
        let paths = result.unwrap();
        assert_eq!(paths.len(), 1);
        let error = paths[0].as_ref().unwrap_err();
        assert_eq!(error.path(), search_only.as_path());
        assert_eq!(error.error().kind(), ErrorKind::PermissionDenied);
    }
}
