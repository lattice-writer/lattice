//! How a change looks: the definitions Lattice adds after latexdiff's own.

use super::ChangesPdfOptions;

/// Where latexdiff's own definitions end; ours follow and win.
pub(super) const PREAMBLE_END: &str = "%DIF END PREAMBLE EXTENSION ADDED BY LATEXDIFF";

/// Under xeCJK only xeCJKfntef lets ulem, which draws every mark, break a
/// line between Chinese characters. xeCJK must already be loaded to be seen.
const CJK_LINE_BREAKS: &str = r"\ifdefined\xeCJKsetup\RequirePackage{xeCJKfntef}\fi
";

/// `tex` with the definitions in `block` after latexdiff's own.
pub(super) fn with_markup(tex: &str, block: &str) -> String {
    let block = format!("{CJK_LINE_BREAKS}{block}");
    if let Some(at) = tex.find(PREAMBLE_END) {
        let end = tex[at..].find('\n').map_or(tex.len(), |line| at + line + 1);
        return format!("{}{block}{}", &tex[..end], &tex[end..]);
    }
    match tex.find("\\begin{document}") {
        Some(at) => format!("{}{block}{}", &tex[..at], &tex[at..]),
        None => tex.to_string(),
    }
}

/// The marks the export sheet asked for.
pub(super) fn markup_definitions(options: ChangesPdfOptions) -> String {
    let added = if options.colour { r"{\protect\color{blue}\uwave{#1}}" } else { r"{\uwave{#1}}" };
    let deleted = match (options.keep_deleted, options.colour) {
        (false, _) => "{}",
        (true, true) => r"{\protect\color{red}\sout{#1}}",
        (true, false) => r"{\sout{#1}}",
    };
    let mut lines = vec!["%DIF LATTICE MARKUP".to_string()];
    if options.margin_bars {
        // In the left margin, where a reader's eye starts each line; grey
        // unless the changes are in colour, when they take the insertions' blue.
        if options.colour {
            lines.push(r"\RequirePackage[leftbars,color]{changebar}".to_string());
            lines.push(r"\cbcolor{blue}".to_string());
        } else {
            lines.push(r"\RequirePackage[leftbars]{changebar}".to_string());
        }
        lines
            .push(format!(r"\renewcommand{{\DIFadd}}[1]{{\protect\cbstart{added}\protect\cbend}}"));
        lines.push(format!(
            r"\renewcommand{{\DIFdel}}[1]{{\protect\cbdelete{deleted}\protect\cbdelete}}"
        ));
    } else {
        lines.push(format!(r"\renewcommand{{\DIFadd}}[1]{{{added}}}"));
        lines.push(format!(r"\renewcommand{{\DIFdel}}[1]{{{deleted}}}"));
    }
    lines.push("%DIF END LATTICE MARKUP".to_string());
    lines.iter().map(|line| format!("{line}\n")).collect()
}
