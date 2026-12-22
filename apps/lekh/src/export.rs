//! export.rs — Markdown text -> a clean HTML page. Kept apart from the UI for testing.
//! WHY: the page can be opened in any browser and printed to PDF from there.

/// Makes text safe for HTML, so "a < b" or "<script>" shows as plain text.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Turns **bold** and *italic* into tags. A mark without a partner stays as typed.
fn inline(s: &str) -> String {
    fn pair(s: &str, mark: &str, tag: &str) -> String {
        let parts: Vec<&str> = s.split(mark).collect();
        let mut out = String::new();
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                let last_unpaired = i == parts.len() - 1 && i % 2 == 1;
                if last_unpaired {
                    out.push_str(mark);
                } else {
                    out.push_str(&if i % 2 == 1 { format!("<{tag}>") } else { format!("</{tag}>") });
                }
            }
            out.push_str(p);
        }
        out
    }
    pair(&pair(&esc(s), "**", "strong"), "*", "em")
}

pub fn to_html(title: &str, text: &str) -> String {
    let mut body = String::new();
    let mut in_list = false;
    for line in text.lines() {
        let item = line.strip_prefix("- ");
        if item.is_some() != in_list {
            body.push_str(if in_list { "</ul>\n" } else { "<ul>\n" });
            in_list = !in_list;
        }
        let html = if let Some(t) = item {
            format!("<li>{}</li>", inline(t))
        } else if let Some(t) = line.strip_prefix("### ") {
            format!("<h3>{}</h3>", inline(t))
        } else if let Some(t) = line.strip_prefix("## ") {
            format!("<h2>{}</h2>", inline(t))
        } else if let Some(t) = line.strip_prefix("# ") {
            format!("<h1>{}</h1>", inline(t))
        } else if line.trim().is_empty() {
            continue;
        } else {
            format!("<p>{}</p>", inline(line))
        };
        body.push_str(&html);
        body.push('\n');
    }
    if in_list {
        body.push_str("</ul>\n");
    }
    format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{}</title><style>body{{font-family:Georgia,'Nirmala UI',serif;max-width:740px;margin:48px auto;padding:0 20px;line-height:1.65;color:#222}}</style></head><body>\n{body}</body></html>\n", esc(title))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escapes_html() {
        let h = to_html("a<b", "1 < 2 & <script>x</script>");
        assert!(h.contains("<title>a&lt;b</title>") && h.contains("1 &lt; 2 &amp; &lt;script&gt;"));
    }
    #[test]
    fn headings_lists_and_styles() {
        let h = to_html("t", "# A\n## B\n### C\n- x\n- **y**\nend *z*");
        for want in ["<h1>A</h1>", "<h2>B</h2>", "<h3>C</h3>", "<ul>\n<li>x</li>\n<li><strong>y</strong></li>\n</ul>", "<p>end <em>z</em></p>"] {
            assert!(h.contains(want), "{want}\n{h}");
        }
    }
    #[test]
    fn lone_star_and_hindi_stay() {
        assert!(to_html("t", "5 * 3").contains("<p>5 * 3</p>"));
        assert!(to_html("t", "नमस्ते").contains("<p>नमस्ते</p>"));
    }
    #[test]
    fn list_at_end_is_closed() {
        assert!(to_html("t", "- a").contains("</li>\n</ul>"));
    }
}
