//! A page that loads by itself, as `[chat] render_html = "always"` loads an
//! agent's HTML fence, gets no network: nobody chose to let it reach a host,
//! and an agent can be led to write a page by what it reads. Its HTML gets a
//! content security policy that keeps it to inline code, data, and the
//! preview scheme's own files, such as the `/.herdr/` kit. A page the person
//! opens with a click loads as a local browser tab's does.

/// What an offline page may load: no web hosts, frames, or form posts.
// i18n: data
const POLICY: &str = "default-src 'none'; \
    script-src 'self' 'unsafe-inline' 'unsafe-eval' herdr-preview: blob:; \
    style-src 'self' 'unsafe-inline' herdr-preview:; \
    img-src 'self' data: blob: herdr-preview:; \
    font-src 'self' data: herdr-preview:; \
    media-src 'self' data: blob: herdr-preview:; \
    worker-src blob:; base-uri 'none'; form-action 'none'";

/// `html` with the offline policy ahead of anything it loads. The policy
/// goes after a leading doctype, so the page keeps its rendering mode, and
/// before the rest: the parser puts it in the head the page then extends.
pub(super) fn offline(html: &str) -> String {
    let meta = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">"); // i18n: data
    let start = html.trim_start();
    let doctype = start
        .get(..9)
        .filter(|head| head.eq_ignore_ascii_case("<!doctype"))
        .and_then(|_| start.find('>'))
        .map_or(0, |end| html.len() - start.len() + end + 1);
    let (before, after) = html.split_at(doctype);
    format!("{before}{meta}{after}")
}

#[cfg(test)]
mod tests {
    use super::offline;

    #[test]
    fn the_policy_comes_first_and_after_a_doctype() {
        let html = "<!DOCTYPE html>\n<html><head><script src=\"https://cdn.test/x.js\">"; // i18n: data
        let page = offline(html);
        assert!(page.starts_with("<!DOCTYPE html><meta http-equiv=\"Content-Security-Policy\""));
        assert!(page.contains("default-src 'none'"));
        assert!(page.find("cdn.test") > page.find("Content-Security-Policy"));
        let bare = offline("<p>hi</p>");
        assert!(bare.starts_with("<meta http-equiv=\"Content-Security-Policy\""));
        assert!(bare.ends_with("<p>hi</p>"));
    }
}
