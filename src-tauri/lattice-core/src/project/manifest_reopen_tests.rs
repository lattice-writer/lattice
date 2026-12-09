use super::manifest::open;
use crate::project::test_support::Fixture;

const ARTICLE: &str = "\\documentclass{article}\n\\begin{document}\nA\n\\end{document}\n";

#[test]
fn an_engine_chosen_in_settings_survives_reopening_a_project_whose_main_names_another() {
    // Reported: a Settings choice of pdfLaTeX came back as the
    // main document's `% !TEX program` engine after every reopen.
    for (label, line) in [
        ("keep-xe", "% !TEX program = xelatex"),
        ("keep-ts", "% !TeX TS-program = xelatex"),
        ("keep-lua", "% !TEX program = lualatex"),
    ] {
        let fixture = Fixture::folder(label, "paper");
        fixture.write("main.tex", format!("{line}\n{ARTICLE}"));
        let first = open(&fixture.root).unwrap();
        assert_ne!(first.manifest.engine, "pdf", "the first open reads {line}");

        let chosen = crate::project::update_manifest_settings(
            &fixture.root,
            crate::project::ManifestSettings {
                engine: Some("pdf".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(chosen.engine, "pdf");

        assert_eq!(open(&fixture.root).unwrap().manifest.engine, "pdf", "{line}");
        assert_eq!(
            fixture.read(".research/project.json").matches("\"engine\": \"pdf\"").count(),
            1
        );
    }
}
