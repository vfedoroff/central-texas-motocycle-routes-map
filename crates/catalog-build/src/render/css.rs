pub const SITE_CSS: &str = include_str!("../../assets/site.css");

/// Return a lightly minified copy of `SITE_CSS` suitable for inlining in `<style>`.
pub fn inline_site_css() -> &'static str {
    static MINIFIED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    MINIFIED.get_or_init(|| minify_css(SITE_CSS)).as_str()
}

fn minify_css(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut in_comment = false;

    while let Some(c) = chars.next() {
        if in_comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_comment = false;
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_comment = true;
            continue;
        }
        out.push(c);
    }

    let mut result = String::with_capacity(out.len());
    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !result.is_empty() {
            result.push('\n');
        }
        let mut prev_space = false;
        for ch in trimmed.chars() {
            if ch == ' ' || ch == '\t' {
                if !prev_space {
                    result.push(' ');
                    prev_space = true;
                }
            } else {
                result.push(ch);
                prev_space = false;
            }
        }
    }
    result
}
