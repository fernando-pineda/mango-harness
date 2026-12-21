use std::f32::consts::{FRAC_PI_2, TAU};

use mh_protocol::settings::{Chief, Command};
use rune::{Color, Cursor, El, Shadow, col, el, row};

use super::drafts::{self, Field};
use super::parts::{
    area, field, field_name, head, help, input, line, primary, select, toggle, two_columns,
};
use super::texts;
use crate::app::AppState;
use crate::avatar::{self, COLORS, EXPRESSIONS, SHAPES};
use crate::theme::Tokens;
use crate::ui::{mono, sans};

const ORBIT: f32 = 296.0;
const ORBIT_RADIUS: f32 = 122.0;
const CHIP: f32 = 36.0;
const PREVIEW: f32 = 148.0;
const ARC_LIFT: [f32; 5] = [0.0, 9.0, 18.0, 9.0, 0.0];

pub fn view(s: &AppState, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let chief = &settings.chief;
    let save = primary(t, "chief-save", texts::SAVE.get(t.lang)).on_press(
        |s: &mut AppState, tx: &mut rune::Tx| {
            drafts::save(s, drafts::CHIEF, texts::SAVED, tx);
        },
    );
    col()
        .child(head(
            t,
            texts::CHIEF.get(t.lang),
            texts::CHIEF_ABOUT.get(t.lang),
            Some(save),
        ))
        .child(
            row()
                .mt(14.0)
                .items_start()
                .gap(28.0)
                .child(picker(s, t, chief))
                .child(form(s, t, chief)),
        )
}

fn update(s: &mut AppState, change: impl FnOnce(&mut Chief)) {
    let mut chief = s.client.state().settings.chief.clone();
    change(&mut chief);
    drafts::send(s, Command::SetChief(chief));
}

fn picker(s: &AppState, t: &Tokens, chief: &Chief) -> El {
    let name = drafts::shown(s, Field::ChiefName, &chief.name);
    col()
        .key("chief-picker")
        .role("group")
        .label(texts::AVATAR.get(t.lang))
        .w(324.0)
        .items_center()
        .child(orbit(t, chief))
        .child(shapes(t, chief))
        .child(colors(t, chief))
        .child(
            row()
                .mt(8.0)
                .center_y()
                .gap(5.0)
                .child(line(name, sans(10.5, 600.0, 15.2, 0.0), t.text_2))
                .child(line("·", sans(10.5, 400.0, 15.2, 0.0), t.muted).a11y_hidden())
                .child(line(
                    &chief.provider,
                    mono(9.5, 400.0, 13.8, -0.02),
                    t.muted,
                )),
        )
}

fn option(key: String, label: String, name: &str, active: bool) -> El {
    el().key(key)
        .role("radio")
        .label(label)
        .help(name)
        .checked(active)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
}

fn orbit(t: &Tokens, chief: &Chief) -> El {
    let paint = avatar::color_of(&chief.avatar);
    let current = avatar::expression_of(&chief.avatar).id;
    let center = ORBIT / 2.0;
    let mut ring = el().size(ORBIT, ORBIT).child(
        el().absolute(center - PREVIEW / 2.0, center - PREVIEW / 2.0)
            .child(avatar::chief(&chief.avatar, PREVIEW)),
    );
    for (at, expression) in EXPRESSIONS.iter().enumerate() {
        let angle = TAU * at as f32 / EXPRESSIONS.len() as f32 - FRAC_PI_2;
        let active = expression.id == current;
        let name = expression.label.get(t.lang);
        let chip = option(
            format!("chief-expression-{}", expression.id),
            texts::expression(t.lang, name),
            name,
            active,
        )
        .size(CHIP, CHIP)
        .absolute(
            center + ORBIT_RADIUS * angle.cos() - CHIP / 2.0,
            center + ORBIT_RADIUS * angle.sin() - CHIP / 2.0,
        )
        .radius(CHIP / 2.0)
        .hover_scale(1.05)
        .child(avatar::chip_face(expression, 30.0))
        .on_press(move |s: &mut AppState| {
            update(s, |chief| chief.avatar.expression = expression.id.into());
        });
        ring = ring.child(avatar::fill(paint, marked(chip, active, t.text_3, t)));
    }
    ring
}

fn shapes(t: &Tokens, chief: &Chief) -> El {
    let paint = avatar::color_of(&chief.avatar);
    let current = avatar::shape_of(&chief.avatar).id;
    let mut arc = row()
        .role("radiogroup")
        .label(texts::AVATAR_SHAPE.get(t.lang))
        .mt(1.0)
        .h(75.0)
        .items_start()
        .gap(4.0);
    for (shape, lift) in SHAPES.iter().zip(ARC_LIFT) {
        let active = shape.id == current;
        let name = shape.label.get(t.lang);
        let border = if active {
            t.line_strong
        } else {
            Color::TRANSPARENT
        };
        arc = arc.child(
            option(
                format!("chief-shape-{}", shape.id),
                texts::shape(t.lang, name),
                name,
                active,
            )
            .size(54.0, 54.0)
            .mt(lift)
            .radius(14.0)
            .border(1.0, border)
            .hover(t.hover)
            .focus_ring(2.0, 0.0, t.blue)
            .child(avatar::silhouette(shape, paint, 46.0).offset(1.0, 1.0))
            .on_press(move |s: &mut AppState| {
                update(s, |chief| chief.avatar.shape = shape.id.into());
            }),
        );
    }
    arc
}

fn colors(t: &Tokens, chief: &Chief) -> El {
    let current = avatar::color_of(&chief.avatar).id;
    let mut bar = row()
        .role("radiogroup")
        .label(texts::AVATAR_COLOR.get(t.lang))
        .mt(5.0)
        .h(38.0)
        .px(9.0)
        .gap(4.0)
        .center_y()
        .radius(19.0)
        .fill(t.canvas)
        .border(1.0, t.line_strong);
    for paint in &COLORS {
        let active = paint.id == current;
        let name = paint.label.get(t.lang);
        let swatch = option(
            format!("chief-color-{}", paint.id),
            texts::color(t.lang, name),
            name,
            active,
        )
        .size(24.0, 24.0)
        .radius(12.0)
        .box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 1.0,
            color: Color::WHITE.alpha(0.16),
            inset: true,
        })
        .hover_scale(1.07)
        .on_press(move |s: &mut AppState| {
            update(s, |chief| chief.avatar.color = paint.id.into());
        });
        let swatch = marked(swatch, active, Color::srgb(paint.ring), t);
        bar = bar.child(avatar::fill(paint, swatch));
    }
    bar
}

fn marked(option: El, active: bool, ring: Color, t: &Tokens) -> El {
    if active {
        option.outline(2.0, 2.0, ring)
    } else {
        option.focus_ring(2.0, 2.0, t.blue)
    }
}

fn form(s: &AppState, t: &Tokens, chief: &Chief) -> El {
    let name = input(
        s,
        t,
        Field::ChiefName,
        "chief-name",
        texts::NAME.get(t.lang),
        false,
    );
    let provider = select(
        s,
        "chief-provider",
        texts::DEFAULT_PROVIDER.get(t.lang),
        &chief.provider,
        provider_ids(s),
        |s, id| update(s, |chief| chief.provider = id.into()),
    )
    .build(t);
    let instructions = area(
        s,
        t,
        Field::ChiefInstructions,
        "chief-instructions",
        texts::INSTRUCTIONS.get(t.lang),
        sans(12.0, 400.0, 18.96, 0.001),
        177.7,
    );
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(14.0)
        .child(two_columns(
            field(t, texts::NAME.get(t.lang), name),
            field(t, texts::DEFAULT_PROVIDER.get(t.lang), provider),
            190.0,
            12.0,
        ))
        .child(
            field(t, texts::INSTRUCTIONS.get(t.lang), instructions)
                .child(help(texts::INSTRUCTIONS_ABOUT.get(t.lang), t)),
        )
        .child(learning(s, t, chief))
}

fn learning(s: &AppState, t: &Tokens, chief: &Chief) -> El {
    let toggle_name = texts::LEARNING_TOGGLE.get(t.lang);
    let learning = &chief.self_learning;
    let off = !learning.enabled;
    let provider = select(
        s,
        "learning-provider",
        texts::LEARNING_PROVIDER.get(t.lang),
        &learning.provider,
        provider_ids(s)
            .into_iter()
            .filter(|id| !models_of(s, id).is_empty())
            .collect(),
        |s, id| {
            let models = models_of(s, id);
            update(s, |chief| {
                let learning = &mut chief.self_learning;
                learning.provider = id.into();
                if !models.contains(&learning.model) {
                    learning.model = models.into_iter().next().unwrap_or_default();
                }
            });
        },
    )
    .disabled(off)
    .build(t);
    let model = select(
        s,
        "learning-model",
        texts::LEARNING_MODEL.get(t.lang),
        &learning.model,
        models_of(s, &learning.provider),
        |s, id| update(s, |chief| chief.self_learning.model = id.into()),
    )
    .disabled(off)
    .build(t);
    let mut note = help(texts::LEARNING_ABOUT.get(t.lang), t);
    if off {
        note = note.opacity(0.5);
    }
    col()
        .pt(14.0)
        .gap(10.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line_soft)
        .border_layout()
        .child(
            row()
                .min_h(22.0)
                .center_y()
                .justify_between()
                .gap(14.0)
                .child(field_name(t, texts::LEARNING.get(t.lang)))
                .child(
                    row()
                        .center_y()
                        .gap(8.0)
                        .child(
                            line(toggle_name, sans(11.0, 400.0, 16.0, 0.0), t.muted).a11y_hidden(),
                        )
                        .child(toggle(t, "learning-toggle", toggle_name, !off, |s| {
                            update(s, |chief| {
                                chief.self_learning.enabled = !chief.self_learning.enabled;
                            });
                        })),
                ),
        )
        .child(two_columns(
            field(t, texts::PROVIDER.get(t.lang), provider),
            field(t, texts::MODEL.get(t.lang), model),
            190.0,
            12.0,
        ))
        .child(note)
}

fn provider_ids(s: &AppState) -> Vec<String> {
    s.client
        .state()
        .settings
        .providers
        .iter()
        .filter(|p| p.enabled)
        .map(|p| p.id.clone())
        .collect()
}

fn models_of(s: &AppState, provider: &str) -> Vec<String> {
    let listed = s.client.state().providers.providers.iter();
    let listed = listed
        .filter(|p| p.id == provider)
        .flat_map(|p| p.models.clone());
    let models: Vec<String> = listed.collect();
    if !models.is_empty() {
        return models;
    }
    let settings = &s.client.state().settings;
    let configured = settings.providers.iter().filter(|p| p.id == provider);
    configured
        .map(|p| p.default_model.clone())
        .filter(|model| !model.is_empty())
        .collect()
}
