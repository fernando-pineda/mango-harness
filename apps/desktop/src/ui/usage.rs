use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Color, El, Icon, LineCap, Path, Shape, canvas, col, el, icon, row, text};

use super::{body_2_medium, caption_1_regular};
use crate::theme::Tokens;

static ANTHROPIC_LOGO: Icon = Icon::svg(
    "provider-anthropic",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M13.827 3.52h3.603L24 20h-3.603l-6.57-16.48zm-7.258 0h3.767L16.906 20h-3.674l-1.343-3.461H5.017l-1.344 3.46H0L6.57 3.522zm4.132 9.959L8.453 7.687 6.205 13.48H10.7z"/></svg>"#,
);

static GOOGLE_LOGO: Icon = Icon::svg(
    "provider-google",
    r##"<svg viewBox="0 0 24 24"><path d="M23 12.245c0-.905-.075-1.565-.236-2.25h-10.54v4.083h6.186c-.124 1.014-.797 2.542-2.294 3.569l-.021.136 3.332 2.53.23.022C21.779 18.417 23 15.593 23 12.245z" fill="#4285F4"/><path d="M12.225 23c3.03 0 5.574-.978 7.433-2.665l-3.542-2.688c-.948.648-2.22 1.1-3.891 1.1a6.745 6.745 0 01-6.386-4.572l-.132.011-3.465 2.628-.045.124C4.043 20.531 7.835 23 12.225 23z" fill="#34A853"/><path d="M5.84 14.175A6.65 6.65 0 015.463 12c0-.758.138-1.491.361-2.175l-.006-.147-3.508-2.67-.115.054A10.831 10.831 0 001 12c0 1.772.436 3.447 1.197 4.938l3.642-2.763z" fill="#FBBC05"/><path d="M12.225 5.253c2.108 0 3.529.892 4.34 1.638l3.167-3.031C17.787 2.088 15.255 1 12.225 1 7.834 1 4.043 3.469 2.197 7.062l3.63 2.763a6.77 6.77 0 016.398-4.572z" fill="#EB4335"/></svg>"##,
);

static OPENAI_LOGO: Icon = Icon::svg(
    "provider-openai",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M22.282 9.821a5.985 5.985 0 0 0-.516-4.91 6.046 6.046 0 0 0-6.51-2.9A6.065 6.065 0 0 0 4.981 4.18a5.985 5.985 0 0 0-3.998 2.9 6.046 6.046 0 0 0 .743 7.097 5.98 5.98 0 0 0 .51 4.911 6.051 6.051 0 0 0 6.515 2.9A5.985 5.985 0 0 0 13.26 24a6.056 6.056 0 0 0 5.772-4.206 5.99 5.99 0 0 0 3.997-2.9 6.056 6.056 0 0 0-.747-7.073zM13.26 22.43a4.476 4.476 0 0 1-2.876-1.04l.141-.081 4.779-2.758a.795.795 0 0 0 .392-.681v-6.737l2.02 1.168a.071.071 0 0 1 .038.052v5.583a4.504 4.504 0 0 1-4.494 4.494zM3.6 18.304a4.47 4.47 0 0 1-.535-3.014l.142.085 4.783 2.759a.771.771 0 0 0 .78 0l5.843-3.369v2.332a.08.08 0 0 1-.033.062L9.74 19.95a4.5 4.5 0 0 1-6.14-1.646zM2.34 7.896a4.485 4.485 0 0 1 2.366-1.973V11.6a.766.766 0 0 0 .388.676l5.815 3.355-2.02 1.168a.076.076 0 0 1-.071 0l-4.83-2.786A4.504 4.504 0 0 1 2.34 7.872zm16.597 3.855-5.833-3.387L15.119 7.2a.076.076 0 0 1 .071 0l4.83 2.791a4.494 4.494 0 0 1-.676 8.105v-5.678a.79.79 0 0 0-.407-.667zm2.01-3.023-.141-.085-4.774-2.782a.776.776 0 0 0-.785 0L9.409 9.23V6.897a.066.066 0 0 1 .028-.061l4.83-2.787a4.5 4.5 0 0 1 6.68 4.66zm-12.64 4.135-2.02-1.164a.08.08 0 0 1-.038-.057V6.075a4.5 4.5 0 0 1 7.375-3.453l-.142.08L8.704 5.46a.795.795 0 0 0-.393.681zm1.097-2.365 2.602-1.5 2.607 1.5v2.999l-2.597 1.5-2.607-1.5Z"/></svg>"#,
);

static OPENCODE_LOGO: Icon = Icon::svg(
    "provider-opencode",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M4 3H20V21H4V3ZM8 7V17H16V7H8ZM10 11H14V15H10V11Z"/></svg>"#,
);

static ZCODE_LOGO: Icon = Icon::svg(
    "provider-zcode",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M4 4H20V7.5L9.5 16.5H20V20H4V16.5L14.5 7.5H4V4Z"/></svg>"#,
);

static GENERIC_LOGO: Icon = Icon::svg(
    "provider-generic",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="12" r="5.5"/></svg>"#,
);

const EFFORT_SUFFIXES: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max"];

pub fn canonical_provider_id(id: &str) -> &str {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        "anthropic"
    } else if trimmed.eq_ignore_ascii_case("fireworks") {
        "opencode"
    } else {
        trimmed
    }
}

pub fn provider_logo(provider: &str) -> &'static Icon {
    match provider.trim().to_ascii_lowercase().as_str() {
        "anthropic" => &ANTHROPIC_LOGO,
        "google" => &GOOGLE_LOGO,
        "openai" => &OPENAI_LOGO,
        "opencode" | "fireworks" => &OPENCODE_LOGO,
        "zcode" => &ZCODE_LOGO,
        _ => &GENERIC_LOGO,
    }
}

pub fn provider_label(id: &str) -> String {
    match id.trim().to_ascii_lowercase().as_str() {
        "anthropic" => "Anthropic".into(),
        "google" => "Google".into(),
        "openai" => "OpenAI".into(),
        "opencode" | "fireworks" => "OpenCode".into(),
        "zcode" => "ZCode".into(),
        "" => "Anthropic".into(),
        other => other
            .split(['-', '_', ' '])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

pub fn strip_effort_suffix(id: &str) -> &str {
    if let Some((base, suffix)) = id.rsplit_once('-')
        && !base.is_empty()
        && EFFORT_SUFFIXES
            .iter()
            .any(|level| level.eq_ignore_ascii_case(suffix))
    {
        return base;
    }
    id
}

fn clean_display_name(name: &str) -> String {
    let trimmed = name.trim();
    if let Some((head, tail)) = trimmed.rsplit_once('(')
        && let Some(inner) = tail.strip_suffix(')')
        && EFFORT_SUFFIXES
            .iter()
            .any(|level| level.eq_ignore_ascii_case(inner.trim()))
    {
        return head.trim().to_owned();
    }
    trimmed.to_owned()
}

fn humanize_segment(raw: &str) -> String {
    let raw = strip_effort_suffix(raw.trim());
    let parts: Vec<&str> = raw
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    let mut out: Vec<String> = Vec::with_capacity(parts.len());
    let mut i = 0;
    while i < parts.len() {
        let part = parts[i];
        let lower = part.to_ascii_lowercase();
        if i + 1 < parts.len()
            && part.chars().all(|c| c.is_ascii_digit())
            && parts[i + 1].chars().all(|c| c.is_ascii_digit())
            && part.len() <= 2
            && parts[i + 1].len() <= 2
        {
            out.push(format!("{part}.{}", parts[i + 1]));
            i += 2;
            continue;
        }
        if lower == "gpt" && i + 1 < parts.len() {
            let next = parts[i + 1];
            if next.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                out.push(format!("GPT-{next}"));
                i += 2;
                continue;
            }
        }
        let formatted = match lower.as_str() {
            "gpt" => "GPT".to_owned(),
            "ai" => "AI".to_owned(),
            "aws" => "AWS".to_owned(),
            "deepseek" => "DeepSeek".to_owned(),
            "opencode" => "OpenCode".to_owned(),
            "openai" => "OpenAI".to_owned(),
            "glm" => "GLM".to_owned(),
            "qwen" => "Qwen".to_owned(),
            "kimi" => "Kimi".to_owned(),
            "minimax" => "MiniMax".to_owned(),
            _ if lower.starts_with('v')
                && lower.len() > 1
                && lower.as_bytes()[1].is_ascii_digit() =>
            {
                format!("V{}", &part[1..])
            }
            _ => {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        };
        out.push(formatted);
        i += 1;
    }
    out.join(" ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDisplay {
    pub name: String,
    pub sub_provider: Option<String>,
    pub full: String,
}

impl ModelDisplay {
    pub fn inline_with_sub_provider(&self) -> String {
        match &self.sub_provider {
            Some(sub) => format!("{} · {sub}", self.name),
            None => self.name.clone(),
        }
    }
}

fn split_composite_label(label: &str) -> ModelDisplay {
    let trimmed = label.trim();
    if let Some((left, right)) = trimmed.rsplit_once(" / ") {
        let sub = left.trim();
        let name = right.trim();
        if !sub.is_empty() && !name.is_empty() {
            return ModelDisplay {
                name: name.to_owned(),
                sub_provider: Some(sub.to_owned()),
                full: format!("{sub} / {name}"),
            };
        }
    }
    ModelDisplay {
        name: trimmed.to_owned(),
        sub_provider: None,
        full: trimmed.to_owned(),
    }
}

pub fn model_display(
    provider: Option<&mh_protocol::providers::Provider>,
    model_id: &str,
) -> ModelDisplay {
    let trimmed = model_id.trim();
    if trimmed.is_empty() {
        return ModelDisplay {
            name: String::new(),
            sub_provider: None,
            full: String::new(),
        };
    }
    let base = strip_effort_suffix(trimmed);
    if let Some(provider) = provider
        && let Some(name) = provider
            .model_names
            .get(trimmed)
            .filter(|n| !n.trim().is_empty())
            .or_else(|| {
                provider
                    .model_names
                    .get(base)
                    .filter(|n| !n.trim().is_empty())
            })
    {
        let cleaned = clean_display_name(name);
        if !cleaned.is_empty() {
            if cleaned.contains(" / ") {
                return split_composite_label(&cleaned);
            }
            let is_raw_slashed_id =
                (cleaned == trimmed || cleaned == base) && cleaned.contains('/');
            if !is_raw_slashed_id {
                return ModelDisplay {
                    name: cleaned.clone(),
                    sub_provider: None,
                    full: cleaned,
                };
            }
        }
    }
    let base = base
        .rsplit_once('\\')
        .filter(|(_, model)| !model.trim().is_empty())
        .map_or(base, |(_, model)| model);
    if let Some((prefix, rest)) = base.split_once('/') {
        let model_part = rest
            .rsplit('/')
            .find(|segment| !segment.is_empty())
            .unwrap_or(rest);
        let left = humanize_segment(prefix);
        let right = humanize_segment(model_part);
        if !left.is_empty() && !right.is_empty() {
            return ModelDisplay {
                full: format!("{left} / {right}"),
                name: right,
                sub_provider: Some(left),
            };
        }
        if !right.is_empty() {
            return ModelDisplay {
                name: right.clone(),
                sub_provider: None,
                full: right,
            };
        }
    }
    let fallback = humanize_segment(base);
    ModelDisplay {
        name: fallback.clone(),
        sub_provider: None,
        full: fallback,
    }
}

pub fn model_display_name(
    provider: Option<&mh_protocol::providers::Provider>,
    model_id: &str,
) -> String {
    model_display(provider, model_id).name
}

pub fn provider_icon(t: &Tokens, provider: &str, size: f32) -> El {
    let glyph = icon(provider_logo(provider), size).a11y_hidden();
    if provider.trim().eq_ignore_ascii_case("google") {
        glyph
    } else {
        glyph.color(t.provider(provider))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RingSize {
    #[default]
    Md,
    Lg,
}

impl RingSize {
    fn side_and_line(self) -> (f32, f32) {
        match self {
            Self::Md => (24.0, 2.5),
            Self::Lg => (32.0, 3.0),
        }
    }

    fn logo(self) -> f32 {
        match self {
            Self::Md => 11.0,
            Self::Lg => 15.0,
        }
    }
}

fn usage_bar_color(t: &Tokens, provider: &str, used_pct: u8) -> Color {
    if used_pct >= 90 {
        t.red
    } else if used_pct >= 70 {
        t.amber
    } else {
        t.provider(provider)
    }
}

pub fn usage_window_bar(
    t: &Tokens,
    provider: &str,
    label: impl Into<String>,
    reset: Option<String>,
    used_pct: u8,
) -> El {
    let b = t.board;
    let pct = used_pct.min(100);
    let pct_text = format!("{pct}%");
    let pct_color = if pct >= 90 {
        b.text_destructive
    } else if pct >= 70 {
        t.amber
    } else {
        b.text_primary
    };
    let mut track = row()
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(b.background_secondary_default)
        .clip_rounded(2.0)
        .a11y_hidden();
    if pct > 0 {
        let color = usage_bar_color(t, provider, pct);
        if pct >= 100 {
            track = track.child(el().grow(1.0).h(4.0).radius(2.0).fill(color));
        } else {
            track = track
                .child(
                    el().w(0.0)
                        .grow(f32::from(pct))
                        .min_w(4.0)
                        .h(4.0)
                        .radius(2.0)
                        .fill(color),
                )
                .child(el().w(0.0).grow(f32::from(100 - pct)).h(4.0));
        }
    }
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .items_baseline()
                .justify_between()
                .gap(8.0)
                .child(
                    text(label.into())
                        .font(body_2_medium())
                        .color(b.text_secondary)
                        .truncate(),
                )
                .child(
                    row()
                        .shrink()
                        .center_y()
                        .gap(6.0)
                        .children(
                            reset
                                .filter(|r| !r.is_empty())
                                .map(|r| text(r).font(caption_1_regular()).color(b.text_tertiary)),
                        )
                        .child(text(pct_text).font(body_2_medium()).color(pct_color)),
                ),
        )
        .child(track)
}

pub fn usage_ring(t: &Tokens, provider: &str, used_pct: u8, size: RingSize) -> El {
    let (side, line) = size.side_and_line();
    let sweep = TAU * f32::from(used_pct.min(100)) / 100.0;
    let arc = |shape: Shape, from: f32, to: f32, color: Color| {
        let path = Path::arc([side / 2.0; 2], (side - line) / 2.0, from, to);
        shape.stroke_path(&path, line, LineCap::Round, color)
    };
    let mut shape = arc(Shape::new(), 0.0, TAU, t.board.border_button_default);
    if used_pct > 0 {
        let start = -FRAC_PI_2;
        shape = arc(shape, start, start + sweep, t.provider(provider));
    }
    el().size(side, side)
        .center()
        .a11y_hidden()
        .child(
            canvas(shape)
                .size(side, side)
                .absolute(0.0, 0.0)
                .a11y_hidden(),
        )
        .child(provider_icon(t, provider, size.logo()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tokens;

    #[test]
    fn provider_logo_maps_known_aliases_and_fallback() {
        assert_eq!(provider_logo("anthropic").name, "provider-anthropic");
        assert_eq!(provider_logo("  Anthropic ").name, "provider-anthropic");
        assert_eq!(provider_logo("google").name, "provider-google");
        assert_eq!(provider_logo("GOOGLE").name, "provider-google");
        assert_eq!(provider_logo("openai").name, "provider-openai");
        assert_eq!(provider_logo("opencode").name, "provider-opencode");
        assert_eq!(provider_logo("fireworks").name, "provider-opencode");
        assert_eq!(provider_logo("Fireworks").name, "provider-opencode");
        assert_eq!(provider_logo("zcode").name, "provider-zcode");
        assert_eq!(provider_logo("ZCode").name, "provider-zcode");
        assert_eq!(provider_logo("").name, "provider-generic");
        assert_eq!(provider_logo("custom-vendor").name, "provider-generic");
    }

    #[test]
    fn canonical_provider_and_labels_handle_aliases_and_case() {
        assert_eq!(canonical_provider_id(""), "anthropic");
        assert_eq!(canonical_provider_id("   "), "anthropic");
        assert_eq!(canonical_provider_id("fireworks"), "opencode");
        assert_eq!(canonical_provider_id("  Fireworks "), "opencode");
        assert_eq!(canonical_provider_id("openai"), "openai");
        assert_eq!(canonical_provider_id("zcode"), "zcode");
        assert_eq!(provider_label("anthropic"), "Anthropic");
        assert_eq!(provider_label("google"), "Google");
        assert_eq!(provider_label("openai"), "OpenAI");
        assert_eq!(provider_label("opencode"), "OpenCode");
        assert_eq!(provider_label("Fireworks"), "OpenCode");
        assert_eq!(provider_label("zcode"), "ZCode");
        assert_eq!(provider_label("custom-vendor"), "Custom Vendor");
        assert_eq!(
            model_display_name(None, "builtin:zai-coding-plan\\GLM-5.3"),
            "GLM 5.3"
        );
    }

    #[test]
    fn composite_model_labels_split_sub_provider_and_keep_distinct_names() {
        let provider = mh_protocol::providers::Provider {
            id: "opencode".into(),
            label: "OpenCode".into(),
            available: true,
            models: vec![
                "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0".into(),
                "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0".into(),
                "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0".into(),
                "openrouter/anthropic/claude-sonnet-4.6".into(),
                "google/gemini-2.5-pro".into(),
            ],
            model_names: std::collections::BTreeMap::from([
                (
                    "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0".into(),
                    "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)".into(),
                ),
                (
                    "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0".into(),
                    "Amazon Bedrock / Claude Fable 5 Opus (20250601) (High)".into(),
                ),
                (
                    "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0".into(),
                    "Amazon Bedrock / Claude Fable 5 Haiku (20250615)".into(),
                ),
                (
                    "openrouter/anthropic/claude-sonnet-4.6".into(),
                    "OpenRouter / Anthropic / Claude Sonnet 4.6".into(),
                ),
                (
                    "google/gemini-2.5-pro".into(),
                    "Gemini 2.5 Pro (03/25)".into(),
                ),
            ]),
            efforts: Vec::new(),
            model_efforts: std::collections::BTreeMap::new(),
            commands: Vec::new(),
            usage: None,
            unavailable_reason: None,
        };

        let sonnet = model_display(
            Some(&provider),
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
        );
        assert_eq!(sonnet.name, "Claude Fable 5 Sonnet (20250514)");
        assert_eq!(sonnet.sub_provider.as_deref(), Some("Amazon Bedrock"));
        assert_eq!(
            sonnet.full,
            "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)"
        );
        assert_eq!(
            sonnet.inline_with_sub_provider(),
            "Claude Fable 5 Sonnet (20250514) · Amazon Bedrock"
        );

        let opus = model_display(
            Some(&provider),
            "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0",
        );
        assert_eq!(opus.name, "Claude Fable 5 Opus (20250601)");
        assert_eq!(opus.sub_provider.as_deref(), Some("Amazon Bedrock"));
        assert_ne!(sonnet.name, opus.name);

        let nested = model_display(Some(&provider), "openrouter/anthropic/claude-sonnet-4.6");
        assert_eq!(nested.name, "Claude Sonnet 4.6");
        assert_eq!(
            nested.sub_provider.as_deref(),
            Some("OpenRouter / Anthropic")
        );

        let dated = model_display(Some(&provider), "google/gemini-2.5-pro");
        assert_eq!(dated.name, "Gemini 2.5 Pro (03/25)");
        assert_eq!(dated.sub_provider, None);

        let fallback = model_display(None, "amazon-bedrock/claude-fable-5-sonnet");
        assert_eq!(fallback.name, "Claude Fable 5 Sonnet");
        assert_eq!(fallback.sub_provider.as_deref(), Some("Amazon Bedrock"));

        // Edge cases: effort-only label, empty trimmed override, trailing slash/backslash
        let mut edge = provider.clone();
        edge.model_names
            .insert("claude-fable-5-high".into(), "  ".into());
        edge.model_names.insert(
            "claude-fable-5".into(),
            "Amazon Bedrock / Claude Fable 5".into(),
        );
        edge.model_names
            .insert("amazon-bedrock/effort-only".into(), "(High)".into());
        let from_base = model_display(Some(&edge), "claude-fable-5-high");
        assert_eq!(from_base.name, "Claude Fable 5");
        assert_eq!(from_base.sub_provider.as_deref(), Some("Amazon Bedrock"));

        let effort_only = model_display(Some(&edge), "amazon-bedrock/effort-only");
        assert_eq!(effort_only.name, "Effort Only");
        assert_eq!(effort_only.sub_provider.as_deref(), Some("Amazon Bedrock"));

        let trailing_slash = model_display(None, "amazon-bedrock/claude-fable-5/");
        assert_eq!(trailing_slash.name, "Claude Fable 5");
        assert_eq!(
            trailing_slash.sub_provider.as_deref(),
            Some("Amazon Bedrock")
        );

        let trailing_backslash = model_display(None, "builtin:zai-coding-plan\\");
        assert!(!trailing_backslash.name.is_empty());
    }

    #[test]
    fn provider_colors_normalize_case_and_fallback() {
        for dark in [false, true] {
            let t = tokens(dark);
            assert_eq!(t.provider("anthropic"), t.provider_anthropic);
            assert_eq!(t.provider(" Anthropic "), t.provider_anthropic);
            assert_eq!(t.provider("GOOGLE"), t.provider_google);
            assert_eq!(t.provider("OpenAI"), t.provider_openai);
            assert_eq!(t.provider("opencode"), t.provider_opencode);
            assert_eq!(t.provider("Fireworks"), t.provider_opencode);
            assert_eq!(t.provider("zcode"), t.provider_zcode);
            assert_eq!(t.provider("ZCODE"), t.provider_zcode);
            assert_eq!(t.provider("unknown-provider"), t.text_3);
            assert_eq!(t.provider(""), t.text_3);
        }
    }
}
