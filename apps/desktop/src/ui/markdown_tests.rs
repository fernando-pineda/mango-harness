use mh_protocol::chat::Role;
use rune::{Env, Runtime};
use rune_kit_core::markdown::{Block, Inline, Style, parse_with_transform};

use super::markdown::{DIALECT, PADDING, only_listed_marks};
use super::plain;
use crate::app::AppState;

const FRAME: f64 = 1.0 / 60.0;
const ID: &str = "m6";

fn chat(source: &str, writing: bool) -> Runtime<AppState> {
    let mut state = AppState::demo();
    state.edit_offline(|w| {
        let message = w.chat.messages.iter_mut().find(|m| m.id == ID).unwrap();
        message.text = source.into();
        w.chat.chief_busy = writing;
    });
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn grow(rt: &mut Runtime<AppState>, piece: &str) {
    rt.update(|s, _| {
        s.edit_offline(|w| {
            let message = w.chat.messages.iter_mut().find(|m| m.id == ID).unwrap();
            message.text.push_str(piece);
        });
    });
    rt.frame(FRAME);
}

fn act(rt: &mut Runtime<AppState>, action: &str) {
    let (x, y) = rt.find(&format!("msg-{ID}")).unwrap();
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    rt.settle_all();
    rt.click(&format!("msg-{ID}-{action}"));
    rt.frame(FRAME);
}

fn message(rt: &Runtime<AppState>) -> rune::ElementInfo {
    let key = format!("msg-{ID}");
    let mut elements = rt.elements().into_iter();
    elements.find(|e| e.key.as_ref() == Some(&key)).unwrap()
}

fn drawn(rt: &Runtime<AppState>) -> Vec<rune::ElementInfo> {
    let inside = format!("msg-{ID}/");
    let elements = rt.elements().into_iter();
    elements
        .filter(|e| e.path.contains(&inside) && !e.exiting)
        .collect()
}

fn lines(rt: &Runtime<AppState>) -> Vec<String> {
    let texts = drawn(rt).into_iter().filter(|e| e.role != "link");
    let texts = texts.filter_map(|e| Some(e.text?.replace(PADDING, "")));
    texts.filter(|text| text != "Chief").collect()
}

fn shown(source: &str) -> Vec<String> {
    lines(&chat(source, false))
}

fn styles(source: &str) -> Vec<(String, Style)> {
    let blocks = parse_with_transform(source, DIALECT, &only_listed_marks(false));
    let [Block::Para(Inline { text, spans, .. })] = &blocks[..] else {
        panic!("{blocks:?}");
    };
    let spans = spans
        .iter()
        .filter(|(_, _, style)| *style != Style::CodePad);
    let spans = spans.map(|&(from, to, style)| (text[from as usize..to as usize].into(), style));
    spans.collect()
}

#[test]
fn bold_italic_and_inline_code_lose_their_marks() {
    assert_eq!(shown("**Frida**, *hoy* y `mh`"), ["Frida, hoy y mh"]);
    let expected = [
        ("Frida", Style::Strong),
        ("hoy", Style::Em),
        ("mh", Style::Code),
    ];
    let expected = expected.map(|(text, style)| (text.to_string(), style));
    assert_eq!(styles("**Frida**, *hoy* y `mh`"), expected);
}

#[test]
fn a_heading_is_a_bold_line_of_the_same_size() {
    for level in 1..=6 {
        let rt = chat(&format!("{} Plan\ntexto", "#".repeat(level)), false);
        let style = |text| {
            let element = drawn(&rt)
                .into_iter()
                .find(|e| e.text.as_deref() == Some(text));
            element.and_then(|e| e.text_style).unwrap()
        };
        let (heading, body) = (style("Plan"), style("texto"));
        assert_eq!((heading.weight, body.weight), (600.0, 400.0));
        assert_eq!(heading.size, body.size);
    }
}

#[test]
fn lists_have_bullets_and_numbers() {
    assert_eq!(
        shown("Pasos:\n- uno\n- dos"),
        ["Pasos:", "•", "uno", "•", "dos"]
    );
}

#[test]
fn a_list_keeps_the_numbers_of_the_text() {
    let cases = [
        ("3. a\n4. b", "3. a 4. b"),
        ("1. a\n1. b\n1. c", "1. a 1. b 1. c"),
        ("1. a\n3. b\n4. c\n9. d", "1. a 3. b 4. c 9. d"),
        ("- x\n  1. a\n  5. b\n- y", "• x 1. a 5. b • y"),
        ("1. a\n   1. b\n   1. c\n2. d", "1. a 1. b 1. c 2. d"),
        ("Pasos\n3. a\n7. b", "Pasos\n3. a\n7. b"),
    ];
    for (source, expected) in cases {
        assert_eq!(shown(source).join(" "), expected);
        let mut rt = chat("", true);
        for piece in source.chars() {
            grow(&mut rt, &piece.to_string());
        }
        assert_eq!(lines(&rt).join(" "), expected, "in pieces");
    }
}

#[test]
fn fenced_code_is_mono_text_without_a_box() {
    for language in ["", "rust", "diff", "mermaid"] {
        let rt = chat(
            &format!("Mira:\n```{language}\n- a | **b**\n+ c\n```"),
            false,
        );
        assert_eq!(lines(&rt), ["Mira:", "- a | **b**\n+ c"], "{language}");
        for element in drawn(&rt) {
            let has_border = element.border_color.is_some_and(|c| c.a > 0.0);
            let has_fill = element.effective_fill.is_some_and(|c| c.a > 0.0);
            assert!(!has_border && !has_fill, "{language}: {element:?}");
            if element.text.is_some_and(|text| text.starts_with('-')) {
                let family = element.text_style.unwrap().family;
                assert_eq!(family.as_deref(), Some("Geist Mono"));
            }
        }
    }
}

#[test]
fn links_open_in_the_browser() {
    let cases = [
        ("mira [el PR](https://github.com/a/b/pull/7)", "el PR"),
        (
            "mira https://github.com/a/b/pull/7",
            "https://github.com/a/b/pull/7",
        ),
        (
            "mira <https://github.com/a/b/pull/7>",
            "https://github.com/a/b/pull/7",
        ),
    ];
    for (source, name) in cases {
        let mut rt = chat(source, false);
        rt.click_by_role("link", name);
        assert_eq!(rt.take_url_requests(), ["https://github.com/a/b/pull/7"]);
    }
    for source in [
        "[a](src/a.rs)",
        "[a](javascript:alert(1))",
        "[a](file:///etc/hosts)",
    ] {
        let rt = chat(source, false);
        assert_eq!(lines(&rt), [source]);
        assert!(drawn(&rt).iter().all(|e| e.role != "link"), "{source}");
    }
}

#[test]
fn everything_else_stays_as_written() {
    let sources = [
        "| a | b |\n|---|:-:|\n| 1 | 2 |",
        "a | b\n--- | ---\n1 | 2",
        "![foto](https://a.com/a_b.png) y ![otra](b.png)",
        "<b>hola</b> <!-- nota -->",
        "<div>\n  **x**\n</div>",
        "> cita\n> 1. [t](u) y 3. a",
        "> - a\n> # b",
        "> ```\n> let x;\n> ```",
        "> [1]: https://b.com",
        "antes\n---\ndespués",
        "~~no~~ ~5~",
        "[1]: https://b.com",
        "$x_1$ y $$y$$",
        "$$E = mc^2$$",
        "<host:puerto> y <javascript:alert(1)>",
        "<frida@a.mx>",
        "<https://a.com/~b>",
        "Escapa < como &lt; y &#124;",
        "> cita\nusa a->b",
        "#deploys\n---\nTodo bien",
        "uno\\\ndos",
        "C:\\Users\\fer\\.ssh y a\\|b",
        "***",
    ];
    for source in sources {
        assert_eq!(shown(source).join("\n"), source);
    }
    assert_eq!(shown("a\n\n---\n\nb"), ["a", "---", "b"]);
    assert_eq!(
        shown("- [ ] uno\n- [x] dos"),
        ["•", "[ ] uno", "•", "[x] dos"]
    );
}

#[test]
fn stray_marks_stay_as_written() {
    let sources = [
        "2 * 3 * 4",
        "2*3*4 y 2 ** 3 ** 4",
        "x**2 + y**2 = z**2",
        "snake_case_name",
        "__init__.py",
        "src/*.ts y lib/*.ts",
        "src/**/*.ts y lib/**/*.ts",
        "\"*\" y \"*.ts\"",
        "mh-*-a y mh-*-b",
        "C:\\Users",
        "lista[0](1)",
        "5 > 3, a < b y #kinal-web",
        "falta **cerrar",
        "falta `cerrar",
        "lista[0] y [nota]",
        "a | b y c ~ d",
    ];
    for source in sources {
        assert_eq!(shown(source), [source]);
    }
    assert_eq!(shown("> cita **b**"), ["> cita b"]);
    assert_eq!(shown("> cita\nusa `a->b`"), ["> cita\nusa a->b"]);
}

#[test]
fn the_cases_of_the_phone_read_the_same() {
    let as_written = [
        "2 * 3 * 4",
        "2*3*4",
        "2 ** 3 ** 4",
        "snake_case_name",
        "src/*.ts y lib/*.ts",
        "*.ts",
        "un **resto sin cerrar",
        "un `resto sin cerrar",
        "a * b",
        "***",
        "[x] hecho",
        "lista[0](1)",
        "[abre](javascript:alert(1))",
        "[a](/ruta)",
        "![foto](https://a.mx/b.png)",
        "~~no~~",
        "src/**/*.ts y lib/**/*.ts",
        "(src/**, lib/**)",
        "x**2 + y**2 = z**2",
        "__init__.py",
        "\"*\" y \"*.ts\"",
        "mh-*-a y mh-*-b",
        "[](/a)",
        "~/bin",
        "| a | b |\n|---|---|",
        "> cita",
        "#web-app",
        "<b>hola</b>",
        "5 < 6 & 7",
    ];
    for source in as_written {
        assert_eq!(shown(source), [source]);
        assert_eq!(plain(source), source);
    }
    let cases = [
        (
            "**Frida** espera *tu* _visto_ en `a**b**.ts`.",
            "Frida espera tu visto en a**b**.ts.",
        ),
        (
            "**uno *dos*** ***tres*** **`cuatro`**",
            "uno dos tres cuatro",
        ),
        ("**Nota:**listo", "Nota:listo"),
        (r"\*no\* C:\Users \[x\](y)", r"*no* C:\Users [x](y)"),
        (
            "Mira [el **PR**](https://a.mx/pull/1_2 \"t\") o https://a.mx/x_y_z.",
            "Mira el PR o https://a.mx/x_y_z.",
        ),
        ("[a](mailto:a@a.mx)", "a"),
        (
            "(https://es.wikipedia.org/wiki/A_(b))",
            "(https://es.wikipedia.org/wiki/A_(b))",
        ),
        (
            "Fue en\n2026. Luego\n\n---\nya",
            "Fue en\n2026. Luego\n---\nya",
        ),
        (
            "## Plan\n- **uno** `a`\n1. [dos](https://a.mx)",
            "Plan\n• uno a\n1. dos",
        ),
        (
            "## Plan *corto* ##\nPrimero:\n- uno\n  sigue\n- dos\n    1. dentro\n    2. otra\n* tres\n\n3. sigue\n\
             ```swift\nlet a = \"**no**\"\n\n  - ni esto\n```\nFin",
            "Plan corto\nPrimero:\n• uno\nsigue\n• dos\n1. dentro\n2. otra\n• tres\n3. sigue\n\
             let a = \"**no**\"\n\n  - ni esto\nFin",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(plain(source), expected);
    }
    assert_eq!(styles("**Nota:**listo")[0], ("Nota:".into(), Style::Strong));
    let arriving = [
        ("ya **casi", "ya casi"),
        ("un **resto\n\notro", "un **resto otro"),
        ("![foto](/a", "![foto](/a"),
        ("~500", "~500"),
    ];
    for (source, expected) in arriving {
        assert_eq!(lines(&chat(source, true)).join(" "), expected);
    }
}

#[test]
fn text_that_arrives_in_pieces_never_shows_a_mark_nor_shrinks() {
    let sources = [
        "Hola **Frida**, *hoy* con `mh gate`:\n- uno **dos**\n- tres\n\n## Plan\n\
         1. abre [el PR](https://github.com/a/b)\n2. listo\n\n```sh\nls\n```\nFin",
        "## **Plan** con `steps.ts`\n**Dos\nlíneas** y **Frida** abrió *un gate* en `steps.ts`, \
         mira [el PR](https://a.mx/1).\n- **uno**\n1. `dos`\n```ts\nconst a = 1\n```",
        "***Nota*** usa `mis_datos | tail ~ $x` y\n\n***listo***\n- `a_b\nc_d` fin",
    ];
    for source in sources {
        let mut rt = chat("", true);
        let mut height = 0.0;
        for piece in source.chars() {
            grow(&mut rt, &piece.to_string());
            let shown = lines(&rt);
            let marks = ['*', '`', '[', ']', '#', '\\'];
            assert!(!shown.iter().any(|text| text.contains(marks)), "{shown:?}");
            assert!(
                !shown
                    .iter()
                    .any(|text| text.contains("\n-") || text.contains("\n1")),
                "{shown:?}"
            );
            let now = message(&rt).rect[3];
            assert!(now + 0.5 >= height, "{shown:?}: {height} to {now}");
            height = now;
        }
        let before = lines(&rt);
        rt.update(|s, _| s.edit_offline(|w| w.chat.chief_busy = false));
        rt.frame(FRAME);
        assert_eq!(lines(&rt), before);
    }
}

#[test]
fn only_the_last_message_of_the_chief_is_still_arriving() {
    let mut rt = chat("listo **sin cerrar", true);
    assert_eq!(lines(&rt), ["listo sin cerrar"]);
    rt.update(|s, _| {
        s.edit_offline(|w| {
            let mut next = w.chat.messages.iter().find(|m| m.id == ID).unwrap().clone();
            next.id = "m7".into();
            w.chat.messages.push(next);
        });
    });
    rt.frame(FRAME);
    assert_eq!(lines(&rt), ["listo **sin cerrar"]);
}

#[test]
fn a_finished_message_keeps_its_last_line_when_the_owner_writes() {
    for source in ["Son:\n12", "- a\n- b\n\n7"] {
        assert_eq!(lines(&chat(source, true)), shown(source));
    }
}

#[test]
fn a_new_word_does_not_draw_the_finished_paragraphs_again() {
    let paragraph = "Revisa **esto** con `mh` en [el PR](https://github.com/a/b).\n\n";
    let mut rt = chat(&paragraph.repeat(200), true);
    grow(&mut rt, "Y ");
    grow(&mut rt, "ahora ");
    assert!(rt.stats.shaped < 20, "{}", rt.stats.shaped);
}

#[test]
fn copy_gives_the_original_and_a_selection_gives_what_is_drawn() {
    let source = "**Frida** abre [el PR](https://a.com)";
    let mut rt = chat(source, false);
    act(&mut rt, "copy");
    assert_eq!(rt.take_copy_request().as_deref(), Some(source));
    rt.update(|_, tx| tx.select_all_text(format!("msg-{ID}")));
    rt.frame(FRAME);
    assert_eq!(rt.selected_text().as_deref(), Some("Frida abre el PR"));
}

#[test]
fn a_screen_reader_and_a_quote_get_the_text_without_marks() {
    let mut rt = chat("**Frida** usa\n- `mh gate`", false);
    let label = message(&rt).label.unwrap();
    assert!(label.ends_with("Frida usa\n• mh gate"), "{label:?}");
    act(&mut rt, "reply");
    let quote = |e: &rune::ElementInfo| e.text.as_deref() == Some("Frida usa • mh gate");
    assert!(rt.elements().iter().any(quote));
}

#[test]
fn the_owner_reads_the_own_message_as_written() {
    let mut state = AppState::demo();
    state.edit_offline(|w| {
        let owner = w.chat.messages.iter_mut().find(|m| m.role == Role::Owner);
        owner.unwrap().text = "usa **dos** `marcas`".into();
    });
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let is_own = |e: &rune::ElementInfo| e.text.as_deref() == Some("usa **dos** `marcas`");
    assert!(rt.elements().iter().any(is_own));
}

#[test]
fn no_mix_of_marks_loses_a_word_or_a_number() {
    let pieces = [
        "a",
        "ñ",
        "漢",
        "🥭a",
        "7",
        ":**",
        " ",
        " ",
        "\n",
        "\n\n",
        "*",
        "**",
        "_",
        " `",
        " ~",
        "|",
        "\n- b",
        "\n> c",
        "\n# d",
        "\n1. e",
        "\n3) f",
        "\n   4. g",
        "\n   - h",
        "[",
        "]",
        "[i](j)",
        "!",
        "<",
        " >",
        "\\",
        "\n---\n\n",
        "\n```\nk\n```\n",
        "$",
        "&lt;",
        "<https://a.b>",
        ":**",
    ];
    let only_words =
        |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).collect() };
    let mut seed: u32 = 7;
    for _ in 0..1_000 {
        let source: String = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            pieces[(seed >> 16) as usize % pieces.len()]
        })
        .take(12)
        .collect();
        assert_eq!(
            only_words(&plain(&source)),
            only_words(&source),
            "{source:?}"
        );
        parse_with_transform(&source, DIALECT, &only_listed_marks(true));
    }
}
