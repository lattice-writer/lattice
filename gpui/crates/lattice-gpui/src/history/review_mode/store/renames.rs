//! Which files gone from their paths are which files now at new ones.

/// A file as tracking last knew or now reads it.
pub(super) struct File {
    pub path: String,
    pub text: String,
    /// The system's number for it, where it gives one.
    pub identity: Option<(u64, u64)>,
}

/// The renames among `gone` and `made`, as (from, to): the same file by the
/// system's number, held by one of each, or else the only one gone and the
/// only one made with that very text. Several alike are left as deletions and new files, so no one's
/// original goes to the wrong name.
pub(super) fn pair(gone: &[File], made: &[File]) -> Vec<(String, String)> {
    let mut moves: Vec<(String, String)> = Vec::new();
    for from in gone {
        let Some(identity) = from.identity else {
            continue;
        };
        let same = |files: &[File]| {
            let mut found = files.iter().filter(|file| file.identity == Some(identity));
            found
                .next()
                .filter(|_| found.next().is_none())
                .map(|file| file.path.clone())
        };
        if let (Some(_), Some(to)) = (same(gone), same(made)) {
            moves.push((from.path.clone(), to));
        }
    }
    let left = |moves: &[(String, String)], file: &File| {
        !moves
            .iter()
            .any(|(from, to)| *from == file.path || *to == file.path)
    };
    let by_identity = moves.clone();
    for from in gone.iter().filter(|file| left(&by_identity, file)) {
        // Text stands in only where the system numbers neither: two files it
        // tells apart are two files.
        let may_be = |file: &File| from.identity.is_none() || file.identity.is_none();
        let alike = |files: &[File]| {
            files
                .iter()
                .filter(|file| left(&by_identity, file) && file.text == from.text)
                .count()
        };
        if from.text.is_empty() || alike(gone) != 1 || alike(made) != 1 {
            continue;
        }
        if let Some(to) = made
            .iter()
            .find(|file| left(&by_identity, file) && may_be(file) && file.text == from.text)
        {
            moves.push((from.path.clone(), to.path.clone()));
        }
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str, identity: Option<u64>) -> File {
        File {
            path: path.to_string(),
            text: text.to_string(),
            identity: identity.map(|number| (1, number)),
        }
    }

    /// Intent: a renamed file keeps its original, and no other file takes it.
    #[test]
    fn a_rename_is_followed_by_file_and_never_guessed_between_copies() {
        let gone = [file("notes.md", "# Notes\n", Some(7))];
        let copies = [
            file("a.md", "# Notes\n", Some(8)),
            file("b.md", "# Notes\n", Some(9)),
        ];
        assert!(pair(&gone, &copies).is_empty());

        // Renamed and edited, or empty: still the same file.
        let moved = [file("c.md", "# Notes, edited\n", Some(7))];
        assert_eq!(
            pair(&gone, &moved),
            [("notes.md".to_string(), "c.md".to_string())]
        );
        assert_eq!(
            pair(&[file("e.md", "", Some(3))], &[file("f.md", "", Some(3))]),
            [("e.md".to_string(), "f.md".to_string())]
        );
        assert!(pair(&[file("e.md", "", None)], &[file("f.md", "", None)]).is_empty());

        // Renamed by case alone, with and without the system's number.
        for number in [Some(7), None] {
            assert_eq!(
                pair(
                    &[file("notes.md", "# Notes\n", number)],
                    &[file("Notes.md", "# Notes\n", number)]
                ),
                [("notes.md".to_string(), "Notes.md".to_string())]
            );
        }

        // One number for two files says nothing about which one moved.
        let linked = [
            file("g.md", "# Edited\n", Some(7)),
            file("h.md", "# Edited\n", Some(7)),
        ];
        assert!(pair(&gone, &linked).is_empty());
        assert!(pair(&linked, &[file("i.md", "# Edited\n", Some(7))]).is_empty());

        let only = [file("d.md", "# Notes\n", None)];
        assert_eq!(
            pair(&gone, &only),
            [("notes.md".to_string(), "d.md".to_string())]
        );
    }
}
