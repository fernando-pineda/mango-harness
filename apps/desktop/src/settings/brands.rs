use rune::{El, Icon, el, icon};

use crate::theme::Tokens;

macro_rules! brands {
    ($($id:literal => $svg:literal;)*) => {
        static BRANDS: &[Icon] = &[$(Icon::svg($id, $svg)),*];
    };
}

brands! {
    "github" => r##"<svg viewBox="0 0 20 20"><path d="M10 2.4a7.6 7.6 0 0 0-2.4 14.8c.4.1.5-.2.5-.4v-1.4c-2 .4-2.5-.9-2.5-.9-.3-.9-.8-1.1-.8-1.1-.7-.5 0-.5 0-.5.8.1 1.2.8 1.2.8.7 1.2 1.8.9 2.3.7.1-.5.3-.9.5-1.1-1.6-.2-3.3-.8-3.3-3.6 0-.8.3-1.4.8-1.9-.1-.2-.4-.9.1-1.9 0 0 .6-.2 2 .8a7 7 0 0 1 3.7 0c1.4-1 2-.8 2-.8.5 1 .2 1.7.1 1.9.5.5.8 1.1.8 1.9 0 2.8-1.7 3.4-3.3 3.6.3.2.5.7.5 1.4v2c0 .2.1.5.5.4A7.6 7.6 0 0 0 10 2.4Z" fill="currentColor"/></svg>"##;
    "linear" => r##"<svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="7.3" fill="none" stroke="#8b8cf0" stroke-width="1.8"/><path d="M4.8 12.4 12.4 4.8M6.8 14.9 14.9 6.8M9.2 16.3 16.3 9.2" fill="none" stroke="#8b8cf0" stroke-width="1.4" stroke-linecap="round"/></svg>"##;
    "slack" => r##"<svg viewBox="0 0 20 20"><g fill="none" stroke-width="2.1" stroke-linecap="round"><path d="M7.6 2.8 6.4 17.2" stroke="#36C5F0"/><path d="M13.6 2.8 12.4 17.2" stroke="#2EB67D"/><path d="M3 7.6 17.2 6.4" stroke="#E01E5A"/><path d="M2.8 13.6 17 12.4" stroke="#ECB22E"/></g></svg>"##;
    "jira" => r##"<svg viewBox="0 0 20 20"><path d="M10 2.6 15.6 8.2c.6.6.6 1.4 0 2L10 15.8 4.4 10.2c-.6-.6-.6-1.4 0-2Z" fill="#4a90e2"/><path d="M10 6.3 12.3 8.6c.4.4.4.9 0 1.3L10 12.2 7.7 9.9c-.4-.4-.4-.9 0-1.3Z" fill="#fff" opacity=".94"/></svg>"##;
    "notion" => r##"<svg viewBox="0 0 20 20"><rect x="3" y="3" width="14" height="14" rx="3" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M7 13.5V6.8l6 6.7V6.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/></svg>"##;
    "gcal" => r##"<svg viewBox="0 0 20 20"><rect x="3" y="4" width="14" height="13" rx="3" fill="#fff" stroke="#4285F0" stroke-width="1.5"/><path d="M3 7.6h14" stroke="#4285F0" stroke-width="1.5"/><path d="M6.9 10.1h2.5L8 11.5c1 0 1.6.5 1.6 1.3s-.7 1.4-1.6 1.4c-.6 0-1.1-.2-1.4-.6M11.4 10.8l1.4-.8v4.2" fill="none" stroke="#4285F0" stroke-width="1" stroke-linejoin="round"/></svg>"##;
    "sentry" => r##"<svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="7.1" fill="none" stroke="#a58df0" stroke-width="1.7"/><path d="M5.6 12.4c.8-3.2 3-5 6.3-5.2M7.8 14.8c.5-2 1.6-3.2 3.7-3.7" fill="none" stroke="#a58df0" stroke-width="1.7" stroke-linecap="round"/></svg>"##;
    "gmail" => r##"<svg viewBox="0 0 20 20"><path d="M3.2 15.8V6.4L10 11.2l6.8-4.8v9.4" fill="none" stroke="#EA4335" stroke-width="1.7" stroke-linejoin="round"/><path d="M3.2 6.4v9.4M16.8 6.4v9.4" fill="none" stroke="#4285F0" stroke-width="1.7" stroke-linecap="round"/><path d="M3.2 6.4 10 11.2l6.8-4.8" fill="none" stroke="#EA4335" stroke-width="1.7" stroke-linejoin="round"/></svg>"##;
    "stripe" => r##"<svg viewBox="0 0 20 20"><rect x="3" y="3" width="14" height="14" rx="4" fill="#635BFF"/><path d="M11.9 7.5c-.7-.5-1.8-.8-2.8-.5-1 .2-1.6.9-1.6 1.7 0 1 .8 1.4 2.2 1.8 1.4.4 2.3.8 2.3 2 0 1.1-1 1.8-2.5 1.9-1.2 0-2.5-.4-3.4-1" fill="none" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/></svg>"##;
    "postgres" => r##"<svg viewBox="0 0 20 20"><g fill="none" stroke="#5b9bd5" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3.2c-3.6 0-6 2.4-6 5.8 0 3.2 2.2 6.6 6 8 3.8-1.4 6-4.8 6-8 0-3.4-2.4-5.8-6-5.8Z"/><path d="M7.2 9.2v1.6M12.8 9.2v1.6M8.4 13.2c1 .8 2.2.8 3.2 0M10 14.6v2.2"/><path d="M4.8 9.6c-.8.3-1.3.9-1.5 1.7M15.2 9.6c.8.3 1.3.9 1.5 1.7"/></g></svg>"##;
    "custom" => r##"<svg viewBox="0 0 20 20"><rect x="3.2" y="3.2" width="13.6" height="13.6" rx="4" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M10 6.6v6.8M6.6 10h6.8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>"##;
}

pub fn tile(t: &Tokens, id: &str) -> El {
    let fallback = &BRANDS[BRANDS.len() - 1];
    let glyph = BRANDS.iter().find(|b| b.name == id).unwrap_or(fallback);
    el().size(30.0, 30.0)
        .center()
        .radius(8.0)
        .fill(t.search_bg)
        .a11y_hidden()
        .child(icon(glyph, 18.0).color(t.text_2))
}
