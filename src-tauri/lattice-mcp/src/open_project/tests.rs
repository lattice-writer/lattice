use super::*;

/// A scratch account: a home with the shared folders, a temporary folder and
/// two project folders that share a name.
struct Account {
    _scratch: tempfile::TempDir,
    root: PathBuf,
    shared: KnownFolders,
}

fn account() -> Account {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    let home = root.join("users/me");
    for folder in ["Desktop", "Downloads", "Documents", "Writing/My Paper", "Old/my-paper"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    std::fs::create_dir_all(root.join("temp/run")).unwrap();
    let shared = KnownFolders {
        desktop: vec![home.join("Desktop")],
        downloads: vec![home.join("Downloads")],
        documents: vec![home.join("Documents")],
        temp: vec![root.join("temp")],
        home: Some(home),
    };
    Account { _scratch: scratch, root, shared }
}

impl Account {
    fn home(&self) -> PathBuf {
        self.shared.home.clone().unwrap()
    }

    fn resolve(&self, asked: &str, known: &[Known]) -> Result<PathBuf, String> {
        resolve(asked, known, &self.shared, 0)
    }
}

fn recent(name: &str, folder: PathBuf) -> Known {
    Known { name: name.to_string(), folder, open: false, opened_at: Some(0) }
}

/// The captain's rule: the home folder, its parents, Desktop, Downloads,
/// Documents, a drive root and the temporary folder are never opened unasked,
/// whatever spelling of the path or name is used. Every folder below in every
/// spelling.
#[test]
fn no_spelling_of_a_shared_folder_opens_it() {
    let account = account();
    let home = account.home();
    let folders = [
        home.clone(),
        account.root.join("users"),
        account.root.clone(),
        home.join("Desktop"),
        home.join("Downloads"),
        home.join("Documents"),
        account.root.join("temp"),
        account.root.join("temp/run"),
        PathBuf::from("/"),
    ];
    for (index, folder) in folders.iter().enumerate() {
        let written = folder.display().to_string();
        let name = folder.file_name().map(|name| name.to_string_lossy().into_owned());
        let mut spellings = vec![
            written.clone(),
            format!("  {written}  "),
            format!("{written}/"),
            format!("{written}/."),
        ];
        if folder.starts_with(&home) {
            let rest = folder.strip_prefix(&home).unwrap().display().to_string();
            spellings.push(format!("~/{rest}"));
            spellings.push(format!("{}/Writing/../{rest}", home.display()));
        }
        #[cfg(unix)]
        {
            let link = account.root.join(format!("users/me/Writing/link-{index}"));
            std::os::unix::fs::symlink(folder, &link).unwrap();
            spellings.push(link.display().to_string());
        }
        // On a volume that ignores letter case, the other case names it too.
        let other_case = written.to_uppercase();
        if Path::new(&other_case).is_dir() {
            spellings.push(other_case);
        }
        for spelling in &spellings {
            let answer = account.resolve(spelling, &[]);
            assert!(answer.is_err(), "{spelling} opened {answer:?}");
        }
        // Named, as a recent project of this folder would be.
        let Some(name) = name else { continue };
        let known = [recent(&name, folder.clone())];
        for spelling in [name.clone(), name.to_uppercase(), format!(" {name} ")] {
            let answer = account.resolve(&spelling, &known);
            assert!(answer.is_err(), "{spelling} opened {answer:?}");
        }
    }
}

#[test]
fn a_folder_inside_a_shared_one_opens_and_an_open_shared_one_is_answered() {
    let account = account();
    let inside = account.home().join("Documents/Thesis");
    std::fs::create_dir(&inside).unwrap();
    assert_eq!(account.resolve("~/Documents/Thesis", &[]), Ok(inside));
    let desktop = account.home().join("Desktop");
    let held = [Known { open: true, ..recent("Desktop", desktop.clone()) }];
    assert_eq!(account.resolve("desktop", &held), Ok(desktop));
}

/// The plan's rule: a name that fits two folders opens neither. Every list of
/// up to three projects over these names and folders, asked every spelling.
#[test]
fn a_name_that_fits_two_folders_opens_neither() {
    let account = account();
    let folders = [
        account.home().join("Writing/My Paper"),
        account.home().join("Old/my-paper"),
        account.home().join("Writing"),
        // A recent project whose folder is gone still counts.
        account.home().join("Gone/my paper"),
    ];
    let names = ["My Paper", "my_paper", "Notes"];
    let projects: Vec<Known> =
        folders.iter().flat_map(|folder| names.map(|name| recent(name, folder.clone()))).collect();
    let spellings = ["My Paper", "my paper", "MY-PAPER", " my_paper ", "My  - Paper"];
    let count = projects.len() + 1;
    for case in 0..count.pow(3) {
        let known: Vec<Known> = [case % count, case / count % count, case / count / count]
            .iter()
            .filter_map(|&pick| projects.get(pick).cloned())
            .collect();
        let fits = |folder: &PathBuf| {
            let held: Vec<&Known> = known.iter().filter(|known| known.folder == *folder).collect();
            !held.is_empty()
                && (held.iter().any(|known| known.name != "Notes") || *folder != folders[2])
        };
        let matching: Vec<&PathBuf> = folders.iter().filter(|folder| fits(folder)).collect();
        for asked in spellings {
            let answer = account.resolve(asked, &known);
            match matching.as_slice() {
                [only] if only.is_dir() => {
                    assert_eq!(answer.as_ref(), Ok(*only), "{asked} of {known:?}")
                }
                [] | [_] => assert!(answer.is_err(), "{asked} of {known:?}: {answer:?}"),
                several => {
                    let refusal = answer.expect_err("two folders match");
                    for folder in several {
                        assert!(refusal.contains(&folder.display().to_string()), "{refusal}");
                    }
                }
            }
        }
    }
}

/// The plan: no match guesses nothing and lists up to ten, those holding the
/// word first, then the recent ones; a missing folder is said to be missing.
#[test]
fn a_name_that_fits_nothing_lists_ten_and_a_gone_folder_is_said_to_be_gone() {
    let account = account();
    let mut known: Vec<Known> = (0..12)
        .map(|index| {
            let folder = account.home().join(format!("Writing/project{index:02}"));
            std::fs::create_dir(&folder).unwrap();
            Known { opened_at: Some(index), ..recent(&format!("project{index:02}"), folder) }
        })
        .collect();
    let paper = account.home().join("Writing/My Paper");
    known.push(recent("My Paper", paper));
    let refusal = account.resolve("pap", &known).unwrap_err();
    let lines: Vec<&str> = refusal.lines().skip(1).collect();
    assert_eq!(lines.len(), 10, "{refusal}");
    assert!(lines[0].starts_with("- My Paper: "), "{refusal}");
    assert!(lines[1].starts_with("- project11: "), "{refusal}");

    let gone = [recent("Gone", account.home().join("Writing/gone"))];
    let refusal = account.resolve("gone", &gone).unwrap_err();
    assert!(refusal.contains("is not there any more"), "{refusal}");
    let refusal = account.resolve("~/Writing/gone", &[]).unwrap_err();
    assert!(refusal.contains("is not there"), "{refusal}");
}

/// The captain's rule, at the moment a window holding a shared folder has
/// closed: it is not opened again.
#[test]
fn a_shared_folder_may_not_be_opened_and_a_folder_inside_one_may() {
    let account = account();
    let documents = account.home().join("Documents");
    assert!(may_open(&documents, &account.shared).is_err());
    let inside = documents.join("Thesis");
    std::fs::create_dir(&inside).unwrap();
    assert_eq!(may_open(&inside, &account.shared), Ok(()));
}

/// The captain's rule, on a Mac: the account's temporary folder is one even
/// when `TMPDIR` names another, and the data volume's root is a drive's root.
#[cfg(target_os = "macos")]
#[test]
fn the_systems_temporary_folder_and_the_data_volumes_root_are_shared() {
    let said = std::process::Command::new("/usr/bin/getconf")
        .arg("DARWIN_USER_TEMP_DIR")
        .output()
        .unwrap();
    let temp = PathBuf::from(String::from_utf8(said.stdout).unwrap().trim());
    let inside = temp.join(format!("lattice-mcp-test-{}", std::process::id()));
    std::fs::create_dir(&inside).unwrap();
    // Nothing known, as when `TMPDIR` points elsewhere.
    let kind = shared_kind(&inside, &with_system_temp(KnownFolders::default()));
    std::fs::remove_dir(&inside).unwrap();
    assert_eq!(kind, Some(SharedFolderKind::Temp));
    assert_eq!(
        shared_kind(Path::new("/System/Volumes/Data"), &KnownFolders::default()),
        Some(SharedFolderKind::DriveRoot)
    );
}
