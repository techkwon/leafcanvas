//! XHTML in SVG with inert, escaped text and static font fallback stacks.
use crate::scene::{finite, number};
use lc_container::{Error, Result};
use lc_model::{
    style::{Style, font_stack},
    text::TextStorage,
};
pub(crate) fn escape(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c == '\t'
                || c == '\n'
                || c == '\r'
                || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}') =>
            {
                out.push(c)
            }
            _ => out.push('\u{fffd}'),
        }
    }
    out
}
/// `wide` marks text of wide scripts: the fallback font sets those wider than
/// the original fonts do, so only they are drawn slightly tighter.
fn css(style: &Style, wide: bool) -> Result<String> {
    finite([style.size])?;
    finite(style.color.0)?;
    if !(0. ..=10000.).contains(&style.size)
        || style.color.0.iter().any(|v| !(0. ..=1.).contains(v))
    {
        return Err(Error::Corrupt("글 서식 범위"));
    }
    Ok(format!(
        "font-family:{};font-size:{}px;{}color:rgba({},{},{},{});font-weight:{};font-style:{}",
        font_stack(style.font.as_deref()),
        number(style.size),
        if wide { "letter-spacing:-0.08em;" } else { "" },
        number(style.color.0[0] * 255.),
        number(style.color.0[1] * 255.),
        number(style.color.0[2] * 255.),
        number(style.color.0[3]),
        if style.bold { "bold" } else { "normal" },
        if style.italic { "italic" } else { "normal" }
    ))
}
/// Approximate unwrapped extent of the text, with a 4 pt inset on each side.
/// Wide scripts advance about one em and other characters about half of one.
pub(crate) fn estimate(storage: &TextStorage) -> Result<[f64; 2]> {
    let (mut width, mut height) = (0f64, 0f64);
    for p in &storage.paragraphs {
        let (mut line, mut tallest) = (0f64, p.style.size);
        for run in &p.runs {
            tallest = tallest.max(run.style.size);
            for c in storage.slice(run.start, run.end)?.chars() {
                if c == '\n' {
                    width = width.max(line);
                    height += tallest * 1.35;
                    line = 0.;
                } else {
                    line += run.style.size * if c >= '\u{1100}' { 0.92 } else { 0.55 };
                }
            }
        }
        width = width.max(line);
        height += tallest * 1.35;
    }
    finite([width, height])?;
    Ok([width + 8., height + 8.])
}
/// `vertical` places the text inside a box with a stored height: 0 top, 1 middle, 2 bottom.
/// `nowrap` keeps each paragraph on one line, running past the stored width.
pub(crate) fn render(
    storage: &TextStorage,
    size: [f64; 2],
    vertical: u8,
    nowrap: bool,
    labels: Option<&[Option<String>]>,
) -> Result<String> {
    finite(size)?;
    if size.iter().any(|v| *v < 0.) {
        return Err(Error::Corrupt("글 크기 범위"));
    }
    // A text box that grows with its text is stored with a zero axis. Lay such
    // an axis out from the text instead of clipping everything away.
    let auto = [size[0] == 0., size[1] == 0.];
    let extent = if auto[0] || auto[1] {
        let estimate = estimate(storage)?;
        [
            if auto[0] { estimate[0] } else { size[0] },
            if auto[1] { estimate[1] } else { size[1] },
        ]
    } else {
        size
    };
    let layout = match auto {
        // A box that grows sideways keeps the edge its text is aligned to:
        // centred text grows both ways and right-aligned text grows leftwards.
        [true, _] => match storage.paragraphs.first().map(|p| p.style.alignment) {
            Some(lc_model::style::Alignment::Center) => {
                "white-space:pre;width:max-content;padding:4px;overflow:visible;transform:translateX(-50%)"
            }
            Some(lc_model::style::Alignment::Right) => {
                "white-space:pre;width:max-content;padding:4px;overflow:visible;transform:translateX(-100%)"
            }
            _ => "white-space:pre;width:max-content;padding:4px;overflow:visible",
        },
        [false, true] => {
            "white-space:pre-wrap;overflow-wrap:anywhere;width:100%;box-sizing:border-box;padding:4px 0;overflow:visible"
        }
        _ if nowrap => match vertical {
            1 => {
                "white-space:pre;width:100%;height:100%;overflow:visible;box-sizing:border-box;padding:4px;display:flex;flex-direction:column;justify-content:center"
            }
            _ => "white-space:pre;width:100%;height:100%;overflow:visible",
        },
        _ => match vertical {
            1 => {
                "white-space:pre-wrap;overflow-wrap:anywhere;width:100%;height:100%;overflow:hidden;box-sizing:border-box;padding:4px;display:flex;flex-direction:column;justify-content:center"
            }
            2 => {
                "white-space:pre-wrap;overflow-wrap:anywhere;width:100%;height:100%;overflow:hidden;box-sizing:border-box;padding:4px;display:flex;flex-direction:column;justify-content:flex-end"
            }
            _ => {
                "white-space:pre-wrap;overflow-wrap:anywhere;width:100%;height:100%;overflow:hidden"
            }
        },
    };
    let mut out = format!(
        "<foreignObject width=\"{}\" height=\"{}\"{} data-lc-storage=\"{}\" data-lc-editability=\"{}\"><div xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"ko\" style=\"{layout}\">",
        number(extent[0]),
        number(extent[1]),
        if auto[0] || auto[1] || nowrap {
            " data-lc-autosize=\"true\" style=\"overflow:visible\""
        } else {
            ""
        },
        storage.id,
        storage.editability.code()
    );
    for (n, p) in storage.paragraphs.iter().enumerate() {
        out.push_str(&format!(
            "<p style=\"margin:0;min-height:1em;text-align:{};{}\">",
            p.style.alignment.css(),
            escape(&css(&p.style, false)?)
        ));
        if let Some(label) = labels.and_then(|all| all.get(n)).and_then(Option::as_ref) {
            // The list label is drawn, not stored text.
            out.push_str(&format!(
                "<span data-lc-label=\"true\" style=\"{}\">{} </span>",
                escape(&css(&p.style, false)?),
                escape(label)
            ));
        }
        for run in &p.runs {
            // Split the run where the script changes, keeping blanks with the
            // text before them.
            let text = storage.slice(run.start, run.end)?;
            let mut start = 0;
            let mut kind = None;
            for (at, c) in text.char_indices() {
                let wide = c >= '\u{1100}';
                if c.is_whitespace() || kind == Some(wide) {
                    continue;
                }
                if let Some(previous) = kind {
                    out.push_str(&format!(
                        "<span style=\"{}\">{}</span>",
                        escape(&css(&run.style, previous)?),
                        escape(&text[start..at])
                    ));
                    start = at;
                }
                kind = Some(wide);
            }
            out.push_str(&format!(
                "<span style=\"{}\">{}</span>",
                escape(&css(&run.style, kind.unwrap_or(false))?),
                escape(&text[start..])
            ));
        }
        out.push_str("</p>");
        if out.len() > 64 * 1024 * 1024 {
            return Err(Error::Limit);
        }
    }
    out.push_str("</div></foreignObject>\n");
    Ok(out)
}
