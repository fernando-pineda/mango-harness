use rune::Icon;

macro_rules! icons {
    ($($name:ident = $id:literal, [$w:literal, $h:literal], $stroke:literal, $body:literal;)*) => {
        $(pub static $name: Icon = Icon::svg(
            $id,
            concat!(
                "<svg viewBox=\"0 0 ", $w, " ", $h, "\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"", $stroke,
                "\" stroke-linecap=\"round\" stroke-linejoin=\"round\">", $body, "</svg>"
            ),
        );)*
    };
}

icons! {
    JOURNEYS = "journeys", [20, 20], 1.5, r#"<circle cx="4.8" cy="5.2" r="2.1"/><circle cx="15.2" cy="7.1" r="2.1"/><circle cx="8.4" cy="15" r="2.1"/><path d="M6.7 6 13 6.8M5.8 7.1l1.8 5.9M14 9l-3.6 4.1"/>"#;
    SETTINGS = "settings", [24, 24], 1.6, r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.09a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.09a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z"/>"#;
    PANEL = "panel", [20, 20], 1.5, r#"<rect x="2.5" y="3.5" width="15" height="13" rx="3"/><path d="M12.5 3.5v13"/>"#;
    SEARCH = "search", [12, 12], 1.5, r#"<circle cx="5.2" cy="5.2" r="3.4"/><path d="M7.8 7.8 10.4 10.4"/>"#;
    PLUS = "plus", [14, 14], 1.6, r#"<path d="M7 2.3v9.4M2.3 7h9.4"/>"#;
    MIC = "mic", [16, 16], 1.5, r#"<rect x="5.6" y="2.2" width="4.8" height="7.2" rx="2.4"/><path d="M3.4 7.4v.8a4.6 4.6 0 0 0 9.2 0v-.8M8 12.8v1.4"/>"#;
    SEND = "send", [16, 16], 1.9, r#"<path d="M8 13V3.4M3.8 7.4 8 3.2l4.2 4.2"/>"#;
    SEND_SMALL = "send-small", [14, 14], 1.8, r#"<path d="M7 11.2V2.8M3.2 6.4 7 2.6l3.8 3.8"/>"#;
    CHEVRON_DOWN = "chevron-down", [12, 12], 1.6, r#"<path d="M2.5 4.5 6 8l3.5-3.5"/>"#;
    CLOSE_SMALL = "close-small", [14, 14], 1.5, r#"<path d="M3.5 3.5l7 7M10.5 3.5l-7 7"/>"#;
    BACK = "back", [14, 14], 1.7, r#"<path d="M8.8 2.6 4.4 7l4.4 4.4"/>"#;
    FORWARD = "forward", [14, 14], 1.7, r#"<path d="M5.2 2.6 9.6 7l-4.4 4.4"/>"#;
    RELOAD = "reload", [14, 14], 1.6, r#"<path d="M11.6 5.3A5 5 0 1 0 12 8"/><path d="M12 2.4v3.2H8.8"/>"#;
    LOCK = "lock", [12, 12], 1.4, r#"<rect x="2.2" y="5.2" width="7.6" height="5.2" rx="1.4"/><path d="M4 5.2V4a2 2 0 0 1 4 0v1.2"/>"#;
    KEY = "key", [14, 14], 1.4, r#"<circle cx="5" cy="8.6" r="2.6"/><path d="M6.9 6.8 11.8 2M9.6 4.2l1.6 1.6M8.2 5.6 9.6 7"/>"#;
    POINTER = "pointer", [14, 14], 1.5, r#"<path d="M3 2.2 11.3 6.5 7.8 7.7 6.3 11.2Z"/>"#;
    CHECK_CIRCLE_LARGE = "check-circle-large", [16, 16], 1.7, r#"<circle cx="8" cy="8" r="6.2"/><path d="M5.2 8.2 7.1 10l4-4.3"/>"#;
    ARROW_RIGHT = "arrow-right", [14, 14], 1.8, r#"<path d="M2.6 7h8.6M7.6 3.2 11.4 7l-3.8 3.8"/>"#;
    CHECK = "check", [14, 14], 1.8, r#"<path d="M2.5 7.2 5.5 10.2 11.4 3.9"/>"#;
    NAV_CHIEF = "nav-chief", [16, 16], 1.4, r#"<circle cx="8" cy="5.4" r="2.5"/><path d="M3.1 13.2c.5-2.4 2.3-3.9 4.9-3.9s4.4 1.5 4.9 3.9"/>"#;
    NAV_PROJECTS = "nav-projects", [16, 16], 1.4, r#"<path d="M2.4 4.8c0-.7.6-1.3 1.3-1.3h2.6l1.4 1.6h4.6c.7 0 1.3.6 1.3 1.3v4.8c0 .7-.6 1.3-1.3 1.3H3.7c-.7 0-1.3-.6-1.3-1.3V4.8Z"/><path d="M8 8.2v3M6.5 9.7h3"/>"#;
    NAV_RULES = "nav-rules", [16, 16], 1.4, r#"<path d="M3.6 2.4h5.2L12.4 6v7.6H3.6V2.4Z"/><path d="M8.8 2.4V6h3.6M5.8 8.2h4.4M5.8 10.5h3.2"/>"#;
    NAV_PROVIDERS = "nav-providers", [16, 16], 1.4, r#"<circle cx="8" cy="8" r="5.2" opacity=".35"/><path d="M8 2.8a5.2 5.2 0 0 1 4.5 7.8"/>"#;
    NAV_CONNECTORS = "nav-connectors", [16, 16], 1.4, r#"<path d="M6 2.8v3M10 2.8v3M4.4 5.8h7.2v1.8a3.6 3.6 0 0 1-7.2 0V5.8ZM8 11.2v2"/>"#;
    NAV_BROWSER = "nav-browser", [16, 16], 1.4, r#"<rect x="2.4" y="3" width="11.2" height="10" rx="2.4"/><path d="M2.4 6h11.2"/><circle cx="4.7" cy="4.6" r=".5" fill="currentColor" stroke="none"/>"#;
    NAV_SHORTCUTS = "nav-shortcuts", [16, 16], 1.4, r#"<rect x="2" y="4.5" width="12" height="7" rx="2"/><path d="M4.8 7.4h.01M7.3 7.4h.01M9.8 7.4h.01M12 7.4h.01M5.4 9.8h5.2"/>"#;
    CHECK_SMALL = "check-small", [12, 12], 1.9, r#"<path d="M2.2 6.2 4.8 8.7 9.8 3.3"/>"#;
    CHECK_CIRCLE = "check-circle", [16, 16], 1.6, r#"<circle cx="8" cy="8" r="6.2"/><path d="M5.2 8.2 7.1 10l3.7-4"/>"#;
    CLOSE = "close", [16, 16], 1.6, r#"<path d="M3.5 3.5l9 9M12.5 3.5l-9 9"/>"#;
    FOLDER = "folder", [16, 16], 1.4, r#"<path d="M2.2 4.6c0-.7.6-1.3 1.3-1.3h2.8l1.5 1.7h4.7c.7 0 1.3.6 1.3 1.3v5.1c0 .7-.6 1.3-1.3 1.3H3.5c-.7 0-1.3-.6-1.3-1.3V4.6Z"/>"#;
    FILE = "file", [12, 14], 1.3, r#"<path d="M2 1.5h5l3 3v8H2z"/><path d="M7 1.5v3h3"/>"#;
    BRANCH = "branch", [12, 14], 1.3, r#"<circle cx="3" cy="3" r="1.4"/><circle cx="9" cy="3.4" r="1.4"/><circle cx="3" cy="11" r="1.4"/><path d="M3 4.4v5.2M9 4.8c0 2.3-3 2-5.2 3"/>"#;
    EXTERNAL = "external", [14, 14], 1.6, r#"<path d="M6 2.8h5.2V8M11.2 2.8 5.2 8.8"/><path d="M9.6 8.4v2.9H2.7V4.4h2.9"/>"#;
    CLOCK = "clock", [14, 14], 1.4, r#"<circle cx="7" cy="7" r="5.2"/><path d="M7 4.2V7l1.9 1.2"/>"#;
    COPY = "copy", [14, 14], 1.35, r#"<rect x="4.6" y="4.6" width="6.8" height="6.8" rx="1.6"/><path d="M9.4 4.6V3.7A1.7 1.7 0 0 0 7.7 2H3.7A1.7 1.7 0 0 0 2 3.7v4a1.7 1.7 0 0 0 1.7 1.7h.9"/>"#;
    EDIT = "edit", [14, 14], 1.35, r#"<path d="M9.4 2.8 11.2 4.6M2.8 11.2l.5-2.4 6.2-6.2a1.2 1.2 0 0 1 1.7 0l.2.2a1.2 1.2 0 0 1 0 1.7L5.2 10.7l-2.4.5Z"/>"#;
    REPLY = "reply", [14, 14], 1.35, r#"<path d="M6.2 3.4 2.8 6.8l3.4 3.4M3.2 6.8h4.6a3.4 3.4 0 0 1 3.4 3.4v.8"/>"#;
    REGENERATE = "regenerate", [14, 14], 1.35, r#"<path d="M11.6 5.4A5 5 0 1 0 12 8"/><path d="M12 2.4v3.2H8.8"/>"#;
    MORE = "more", [14, 14], 0.0, r#"<g fill="currentColor" stroke="none"><circle cx="3" cy="7" r="1.05"/><circle cx="7" cy="7" r="1.05"/><circle cx="11" cy="7" r="1.05"/></g>"#;
    ROUTED = "routed", [12, 12], 1.5, r#"<path d="M3 9 9 3M4.2 3H9v4.8"/>"#;
    CHEVRON_RIGHT = "chevron-right", [8, 8], 1.4, r#"<path d="M2.6 1.2 5.6 4 2.6 6.8"/>"#;
    COPY_FIELD = "copy-field", [14, 14], 1.4, r#"<rect x="4.6" y="4.6" width="7" height="7" rx="1.6"/><path d="M9.4 4.6V3.8c0-.9-.7-1.6-1.6-1.6H3.8c-.9 0-1.6.7-1.6 1.6v4c0 .9.7 1.6 1.6 1.6h.8"/>"#;
    BACK_SMALL = "back-small", [14, 14], 1.6, r#"<path d="M8.4 2.6 4 7l4.4 4.4"/>"#;
    OPEN = "open", [12, 12], 1.5, r#"<path d="M2.5 6h7M6.5 3l3 3-3 3"/>"#;
    MOON = "moon", [12, 12], 1.2, r#"<path d="M9.8 7.4A4.4 4.4 0 0 1 4.6 2.2 4.4 4.4 0 1 0 9.8 7.4Z"/>"#;
    SUN = "sun", [12, 12], 1.2, r#"<circle cx="6" cy="6" r="2.2"/><path d="M6 1.2v1.2M6 9.6v1.2M1.2 6h1.2M9.6 6h1.2M2.6 2.6l.9.9M8.5 8.5l.9.9M9.4 2.6l-.9.9M3.5 8.5l-.9.9"/>"#;
    NAV_GENERAL = "nav-general", [16, 16], 1.4, r#"<path d="M2.5 4.5h2M7.5 4.5h6M2.5 8h6.2M11.7 8h1.8M2.5 11.5h1.2M6.7 11.5h6.8"/><circle cx="6" cy="4.5" r="1.5"/><circle cx="10.2" cy="8" r="1.5"/><circle cx="5.2" cy="11.5" r="1.5"/>"#;
}
