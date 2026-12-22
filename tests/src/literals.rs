use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::Lit;

#[derive(Debug, PartialEq)]
pub struct Literal {
    pub line: usize,
    pub text: String,
}

pub fn in_rust(source: &str) -> Vec<Literal> {
    let mut literals = Vec::new();
    visit(source.parse().expect("valid Rust"), &mut literals);
    literals
}

fn visit(tokens: TokenStream, literals: &mut Vec<Literal>) {
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Punct(mark) if mark.as_char() == '#' => {
                let Some(TokenTree::Group(attribute)) = tokens.peek() else {
                    continue;
                };
                let attribute = attribute.stream().to_string().replace(' ', "");
                if attribute == "cfg(test)" {
                    tokens.find(ends_item);
                }
            }
            TokenTree::Group(group) => visit(group.stream(), literals),
            TokenTree::Literal(literal) => {
                let line = literal.span().start().line;
                if let Lit::Str(text) = Lit::new(literal) {
                    let text = text.value();
                    literals.push(Literal { line, text });
                }
            }
            _ => {}
        }
    }
}

fn ends_item(token: &TokenTree) -> bool {
    match token {
        TokenTree::Punct(mark) => mark.as_char() == ';',
        TokenTree::Group(group) => group.delimiter() == Delimiter::Brace,
        _ => false,
    }
}

pub fn in_swift(source: &str) -> Vec<Literal> {
    let mut swift = Swift {
        rest: source,
        line: 1,
        literals: Vec::new(),
    };
    while !swift.rest.is_empty() {
        swift.code();
    }
    swift.literals
}

struct Swift<'a> {
    rest: &'a str,
    line: usize,
    literals: Vec<Literal>,
}

impl Swift<'_> {
    fn take(&mut self, bytes: usize) {
        let (taken, rest) = self.rest.split_at(bytes.min(self.rest.len()));
        self.line += taken.matches('\n').count();
        self.rest = rest;
    }

    fn take_past(&mut self, end: &str) {
        self.take(
            self.rest
                .find(end)
                .map_or(self.rest.len(), |at| at + end.len()),
        );
    }

    fn next(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.take(c.len_utf8());
        Some(c)
    }

    fn code(&mut self) {
        let mut depth = 0;
        loop {
            if self.rest.starts_with("//") {
                self.take_past("\n");
            } else if self.rest.starts_with("/*") {
                self.take_past("*/");
            } else if self.rest.starts_with('"') {
                self.string();
            } else {
                match self.next() {
                    Some('(') => depth += 1,
                    Some(')') if depth > 0 => depth -= 1,
                    Some(')') | None => return,
                    Some(_) => {}
                }
            }
        }
    }

    fn string(&mut self) {
        let end = if self.rest.starts_with("\"\"\"") {
            "\"\"\""
        } else {
            "\""
        };
        let line = self.line;
        self.take(end.len());
        let mut text = String::new();
        while !self.rest.is_empty() && !self.rest.starts_with(end) {
            match self.next() {
                Some('\\') => match self.next() {
                    Some('(') => self.code(),
                    Some('n') => text.push('\n'),
                    Some(c) => text.push(c),
                    None => {}
                },
                Some(c) => text.push(c),
                None => {}
            }
        }
        self.take(end.len());
        self.literals.push(Literal { line, text });
    }
}

fn texts(literals: Vec<Literal>) -> Vec<(usize, String)> {
    literals.into_iter().map(|l| (l.line, l.text)).collect()
}

#[test]
fn rust_literals_are_read_from_shipped_code_only() {
    let source = r##"
        /// "doc"
        #[error("one\n{0}")]
        struct Failed; // "comment"
        #[cfg(test)]
        mod tests { const T: &str = "test"; }
        #[cfg(test)]
        mod more;
        fn view() { label(format!(r#"two "quoted""#), b"bytes", 'c') }
    "##;
    let expected = [
        (2, r#" "doc""#.into()),
        (3, "one\n{0}".into()),
        (9, r#"two "quoted""#.into()),
    ];
    assert_eq!(texts(in_rust(source)), expected);
}

#[test]
fn swift_literals_are_read_from_code_only() {
    let source = r#"// "comment"
/* "block" */ Text("one", "two")
let t = """
  three
  """
Text("say \"four\"\nfive")
Text("\(old ? "six" : f("seven")) eight")
"#;
    let expected = [
        (2, "one"),
        (2, "two"),
        (3, "\n  three\n  "),
        (6, "say \"four\"\nfive"),
        (7, "six"),
        (7, "seven"),
        (7, " eight"),
    ];
    let expected = expected.map(|(line, text)| (line, text.to_owned()));
    assert_eq!(texts(in_swift(source)), expected);
}
