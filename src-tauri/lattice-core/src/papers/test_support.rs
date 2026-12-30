//! Fixtures shared by the papers tests.

use super::bundle::PaperMetadata;
use crate::project;
use crate::test_support::TempDir;
use std::fs;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

/// A new project whose primary bibliography holds `bibliography`. Its scratch
/// parent directory doubles as a place for fixture tools.
pub(super) struct TestProject {
    pub(super) root: PathBuf,
    pub(super) parent: TempDir,
}

impl TestProject {
    pub(super) fn new(bibliography: &str) -> Self {
        let parent = TempDir::new("papers");
        let root = project::create(&parent, "paper").unwrap();
        fs::write(root.join("references.bib"), bibliography).unwrap();
        Self { root, parent }
    }

    /// Write a project file, creating its directories; returns its path.
    pub(super) fn write(&self, relative: &str, contents: &str) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    pub(super) fn bibliography(&self) -> String {
        fs::read_to_string(self.root.join("references.bib")).unwrap()
    }

    /// A complete bundle under `metadata`'s key: `markdown` as its paper, an
    /// empty asset manifest, and the metadata itself.
    pub(super) fn write_bundle(&self, markdown: &str, metadata: &PaperMetadata) {
        let dir = format!(".research/papers/{}", metadata.arxiv_id);
        self.write(&format!("{dir}/paper.md"), markdown);
        self.write(
            &format!("{dir}/paper_assets/manifest.json"),
            r#"{"schema_version":1,"assets":[]}"#,
        );
        self.write(&format!("{dir}/metadata.json"), &serde_json::to_string(metadata).unwrap());
    }
}

/// Tool binary overrides are process-wide environment variables. Serialize
/// the tests that invoke bibcite with the ones that replace it with a fixture
/// binary, or parallel test execution can edit an unrelated bibliography
/// through a fixture's deliberately narrow CLI contract.
#[cfg(unix)]
static TOOL_OVERRIDE_LOCK: Mutex<()> = Mutex::new(());

#[cfg(unix)]
pub(super) fn tool_lock() -> MutexGuard<'static, ()> {
    TOOL_OVERRIDE_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `tool` from `path` instead of uvx until dropped.
#[cfg(unix)]
pub(super) struct ToolOverride {
    name: &'static str,
    previous: Option<std::ffi::OsString>,
}

#[cfg(unix)]
impl ToolOverride {
    pub(super) fn set(tool: &crate::commands::UvTool, path: &Path) -> Self {
        let previous = std::env::var_os(tool.override_env);
        std::env::set_var(tool.override_env, path);
        forget_literature_answers();
        Self { name: tool.override_env, previous }
    }
}

/// A remembered lookup answer belongs to the tool that gave it, and a
/// public-service pause to the fixture that refused: tests that swap the tool
/// start, and leave, with neither.
#[cfg(unix)]
fn forget_literature_answers() {
    super::import::forget_resolved_dois();
    super::upgrade::forget_checks();
    crate::project::forget_doi_citations();
    crate::commands::reset_public_service();
}

#[cfg(unix)]
impl Drop for ToolOverride {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(value) => std::env::set_var(self.name, value),
            None => std::env::remove_var(self.name),
        }
        forget_literature_answers();
    }
}

#[cfg(unix)]
pub(super) fn write_test_tool(path: &Path, contents: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// `bibcite` is an integration boundary, not the behavior under test in the
/// project-transaction cases. Keep those tests hermetic while preserving the
/// exact add command shape production uses; nothing runs `tidy`.
#[cfg(unix)]
pub(super) fn fake_bibcite(parent: &Path) -> PathBuf {
    let path = parent.join("fake-bibcite");
    write_test_tool(
        &path,
        concat!(
            "#!/bin/sh\n",
            "set -eu\n",
            "case \"$1\" in\n",
            "  add)\n",
            "    cat >> \"$3\" <<'BIB'\n",
            "@article{stub2024,\n",
            "  title = {A Paper Without A Rendering},\n",
            "  eprint = {2401.99999},\n",
            "  doi = {10.1234/example},\n",
            "}\n",
            "BIB\n",
            "    printf '{\"key\": \"stub2024\"}\\n'\n",
            "    ;;\n",
            "  *) exit 2 ;;\n",
            "esac\n",
        ),
    );
    path
}

/// A bibcite that accepts only `add --no-tidy <file> --bibtex <entry>` and
/// writes the supplied entry back verbatim.
#[cfg(unix)]
pub(super) fn fake_raw_bibcite(parent: &Path) -> PathBuf {
    let path = parent.join("bibcite-raw");
    write_test_tool(
        &path,
        concat!(
            "#!/bin/sh\nset -eu\n",
            "[ \"$1\" = add ] && [ \"$2\" = --no-tidy ] && [ \"$4\" = --bibtex ] || exit 23\n",
            "printf '%s\\n' \"$5\" > \"$3\"\n",
            "printf '{\"key\":\"fixture\"}\\n'\n",
        ),
    );
    path
}

/// A bibcite that a site refuses, as microsoft.ai refuses 0.6.14: `get` reads
/// `url` only from a `--pdf` file holding `pdf`. Supplied BibTeX is written
/// back as it is.
#[cfg(unix)]
pub(super) fn refused_bibcite(project: &TestProject, url: &str, pdf: &[u8]) -> PathBuf {
    let fields = serde_json::json!({
        "author": {"status": "read", "value": "{The Microsoft AI Team}", "from": "original",
            "source": "BibTeX printed in the PDF", "url": url},
        "year": {"status": "read", "value": "2026", "from": "original",
            "source": "BibTeX printed in the PDF", "url": url},
    });
    let read = serde_json::json!({"action": "resolved", "source": "webpage",
        "evidence": {"source": "webpage", "document": "PDF", "url": url, "fields": fields}});
    let reason = format!("could not read {url}: the page answered 403");
    let refused = serde_json::json!({"action": "failed", "query": url, "reason": reason,
        "exit_code": 2});
    let read = project.parent.write("read.json", read.to_string());
    let refused = project.parent.write("refused.json", refused.to_string());
    let expected = project.parent.write("expected.pdf", pdf);
    let path = project.parent.join("bibcite-refused");
    write_test_tool(
        &path,
        &format!(
            r#"#!/bin/sh
set -eu
if [ "$1" = get ]; then
  if [ "$3" = '{url}' ] && [ "${{4-}}" = --pdf ] && cmp -s "$5" '{expected}'; then
    cat '{read}'
  else
    cat '{refused}'
    exit 2
  fi
else
  [ "$4" = --bibtex ] || exit 23
  printf '%s\n' "$5" > "$3"
  echo '{{"key": "fixture"}}'
fi
"#,
            expected = expected.display(),
            read = read.display(),
            refused = refused.display(),
        ),
    );
    path
}

/// Serve `body` as a PDF to exactly one request, at a `.PDF` URL with a query
/// string.
pub(super) fn serve_once(body: Vec<u8>) -> (String, JoinHandle<()>) {
    let (base, server) = crate::literature_service::serve_once(move |request| {
        let pdf = tiny_http::Header::from_bytes(b"Content-Type", b"application/pdf").unwrap();
        request.respond(tiny_http::Response::from_data(body).with_header(pdf)).unwrap();
    });
    (format!("{base}/report.PDF?download=1"), server)
}

/// Serve `body` under `content_type` to `requests` requests, at an address
/// whose path says nothing of a PDF.
pub(super) fn serve_file_times(
    body: Vec<u8>, content_type: &'static str, requests: usize,
) -> (String, JoinHandle<()>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/papers/report", server.server_addr());
    let handle = std::thread::spawn(move || {
        for _ in 0..requests {
            let request = server
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .expect("a request");
            let header =
                tiny_http::Header::from_bytes(b"Content-Type", content_type.as_bytes()).unwrap();
            request.respond(tiny_http::Response::from_data(body.clone()).with_header(header)).ok();
        }
    });
    (url, handle)
}

/// A complete one-page PDF, with asymmetric title/body and enough text to
/// distinguish successful conversion from an empty placeholder.
#[cfg(unix)]
pub(super) fn one_page_pdf() -> Vec<u8> {
    pdf_lines("Direct PDF Study", &["Evidence from the imported report remains readable."; 8])
}

/// A one-page PDF with `title` in large type, then `lines` below it.
#[cfg(unix)]
pub(super) fn pdf_lines(title: &str, lines: &[&str]) -> Vec<u8> {
    let stream = format!(
        "BT /F1 22 Tf 50 750 Td ({title}) Tj /F1 12 Tf {} ET",
        lines.iter().map(|line| format!("0 -18 Td ({line}) Tj ")).collect::<String>()
    );
    let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
            format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
    pdf.into_bytes()
}

/// A local stand-in for GitHub's hosts: serves `(path, status, body)` routes
/// to any number of requests, `404` for the rest.
#[cfg(unix)]
pub(super) fn serve_routes(routes: Vec<(String, u16, Vec<u8>)>) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr());
    std::thread::spawn(move || {
        while let Ok(Some(request)) = server.recv_timeout(std::time::Duration::from_secs(5)) {
            let path = request.url().split('?').next().unwrap_or("").to_string();
            let route = routes.iter().find(|(route, _, _)| *route == path);
            let (status, body) = route.map_or((404, Vec::new()), |(_, s, b)| (*s, b.clone()));
            let _ = request.respond(tiny_http::Response::from_data(body).with_status_code(status));
        }
    });
    base
}
