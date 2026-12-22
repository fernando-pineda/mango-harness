use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use percent_encoding::percent_decode_str;
use serde_json::Number;
use url::Url;

use crate::target::TOKEN_LENGTH;

const MASK: &[u8] = b"[redacted]";
const SHORTEST_IN_ERRORS: usize = 4;
const SHORTEST_IN_ANSWERS: usize = 8;

type Forms = Vec<Vec<u8>>;

enum Found {
    Whole(usize),
    Start,
    Nothing,
}

pub struct Redactor {
    secrets: Vec<Vec<Forms>>,
    held: Vec<u8>,
}

impl Redactor {
    pub fn new(secrets: impl IntoIterator<Item = Vec<u8>>, is_answer: bool) -> Self {
        let counts = |secret: &Vec<u8>| {
            if is_answer {
                let is_number = serde_json::from_slice::<Number>(secret).is_ok();
                secret.len() >= SHORTEST_IN_ANSWERS && !is_number
            } else {
                secret.len() >= SHORTEST_IN_ERRORS
            }
        };
        let secrets = secrets.into_iter().filter(counts);
        Self {
            secrets: secrets.map(characters).collect(),
            held: Vec::new(),
        }
    }

    pub fn pass(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(chunk);
        self.release(false)
    }

    pub fn finish(&mut self) -> Vec<u8> {
        self.release(true)
    }

    fn release(&mut self, is_end: bool) -> Vec<u8> {
        let input = std::mem::take(&mut self.held);
        let mut output = Vec::with_capacity(input.len());
        let mut rest = input.as_slice();
        while let Some(first) = rest.first() {
            let mut longest = 0;
            for secret in &self.secrets {
                match find(rest, secret, is_end) {
                    Found::Whole(length) => longest = longest.max(length),
                    Found::Start => {
                        self.held = rest.to_vec();
                        return output;
                    }
                    Found::Nothing => {}
                }
            }
            if longest == 0 {
                output.push(*first);
                rest = &rest[1..];
            } else {
                output.extend_from_slice(MASK);
                rest = &rest[longest..];
            }
        }
        output
    }
}

fn characters(secret: Vec<u8>) -> Vec<Forms> {
    match String::from_utf8(secret) {
        Ok(text) => text.chars().map(forms).collect(),
        Err(e) => {
            let bytes = e.into_bytes().into_iter();
            bytes
                .map(|byte| vec![vec![byte], percent(&[byte])])
                .collect()
        }
    }
}

fn forms(character: char) -> Forms {
    let raw = character.to_string().into_bytes();
    let units = character.encode_utf16(&mut [0; 2]).to_vec();
    let units = units.iter().map(|unit| format!("\\u{unit:04x}"));
    let mut escapes = vec![units.collect::<String>()];
    if ['"', '\\', '/'].contains(&character) {
        escapes.push(format!("\\{character}"));
    }
    let nested = |escape: &String| escape.replace('\\', r"\\").replace('"', "\\\"");
    let nested: Vec<_> = escapes.iter().map(nested).collect();
    let mut forms = vec![percent(&raw), raw];
    forms.extend((character == ' ').then(|| b"+".to_vec()));
    forms.extend(escapes.into_iter().chain(nested).map(String::into_bytes));
    forms
}

fn percent(bytes: &[u8]) -> Vec<u8> {
    let encoded = bytes.iter().map(|byte| format!("%{byte:02x}"));
    encoded.collect::<String>().into_bytes()
}

fn find(input: &[u8], secret: &[Forms], is_end: bool) -> Found {
    let begins = |form: &Vec<u8>| form.first() == input.first();
    if !secret.first().is_some_and(|forms| forms.iter().any(begins)) {
        return Found::Nothing;
    }
    let mut ends = vec![0];
    let mut is_cut = false;
    for forms in secret {
        let mut next = Vec::new();
        for end in ends {
            let rest = &input[end..];
            for form in forms {
                let shared = rest.len().min(form.len());
                let is_same = match form[0] {
                    b'%' | b'\\' => rest[..shared].eq_ignore_ascii_case(&form[..shared]),
                    _ => rest[..shared] == form[..shared],
                };
                if is_same && shared == form.len() {
                    next.push(end + shared);
                } else if is_same {
                    is_cut = !is_end;
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        ends = next;
    }
    match ends.last() {
        _ if is_cut => Found::Start,
        Some(end) => Found::Whole(*end),
        None => Found::Nothing,
    }
}

pub fn in_header(value: &[u8]) -> Vec<Vec<u8>> {
    let value = value.trim_ascii();
    let mut secrets = vec![value.to_vec()];
    let Some(space) = value.iter().position(|byte| *byte == b' ') else {
        return secrets;
    };
    let (scheme, secret) = (&value[..space], value[space..].trim_ascii());
    let padding = secret.iter().rev().take_while(|byte| **byte == b'=');
    let secret = &secret[..secret.len() - padding.count()];
    secrets.push(secret.to_vec());
    if scheme.eq_ignore_ascii_case(b"basic")
        && let Ok(account) = STANDARD_NO_PAD.decode(secret)
    {
        let mut parts = account.splitn(2, |byte| *byte == b':');
        let (user, password) = (parts.next(), parts.next());
        secrets.extend(in_account(
            user.unwrap_or_default(),
            password.unwrap_or_default(),
        ));
    }
    secrets
}

pub fn in_url(url: &Url, is_answer: bool) -> Vec<Vec<u8>> {
    let decoded = |part: &str| percent_decode_str(part).collect::<Vec<u8>>();
    let password = decoded(url.password().unwrap_or_default());
    let mut secrets = in_account(&decoded(url.username()), &password);
    let segments = url.path_segments().into_iter().flatten();
    secrets.extend(segments.filter(|s| s.len() >= TOKEN_LENGTH).map(decoded));
    if !is_answer {
        secrets.extend(
            url.query_pairs()
                .map(|(_, value)| value.as_bytes().to_vec()),
        );
    }
    secrets
}

pub fn in_account(user: &[u8], password: &[u8]) -> Vec<Vec<u8>> {
    let is_password_empty = password.len() < SHORTEST_IN_ERRORS;
    let secret = if is_password_empty { user } else { password };
    let basic = STANDARD_NO_PAD.encode([user, b":", password].concat());
    vec![secret.to_vec(), basic.into_bytes()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "xoxp-1/2 \"%25\\\u{f1}%";

    fn redacted(chunks: &[&[u8]], secrets: &[&str], is_answer: bool) -> String {
        let secrets = secrets.iter().map(|secret| secret.as_bytes().to_vec());
        let mut redactor = Redactor::new(secrets, is_answer);
        let mut output: Vec<u8> = chunks.iter().flat_map(|c| redactor.pass(c)).collect();
        output.extend(redactor.finish());
        String::from_utf8(output).unwrap()
    }

    fn in_json(text: &str) -> String {
        let quoted = serde_json::to_string(text).unwrap().replace('/', "\\/");
        quoted[1..quoted.len() - 1].to_owned()
    }

    #[test]
    fn a_secret_is_found_in_every_form_and_at_every_split() {
        let units = TOKEN.encode_utf16().map(|unit| format!("\\u{unit:04X}"));
        let bytes = TOKEN.bytes().map(|byte| format!("%{byte:02X}"));
        let percent: String = bytes.collect();
        for echoed in [
            TOKEN.to_owned(),
            in_json(TOKEN),
            in_json(TOKEN).replace('\u{f1}', "\\u00f1"),
            in_json(&in_json(TOKEN).replace('\u{f1}', "\\u00f1")).replace("\\/", "/"),
            url::form_urlencoded::byte_serialize(TOKEN.as_bytes()).collect(),
            percent.to_lowercase(),
            percent,
            units.collect(),
        ] {
            for end in ["", ", xoxp-1/2 is only a part"] {
                let body = format!("bad token {echoed}{end}");
                let expected = format!("bad token [redacted]{end}");
                for split in 0..=body.len() {
                    let (start, end) = body.as_bytes().split_at(split);
                    assert_eq!(redacted(&[start, end], &[TOKEN], false), expected);
                }
                let bytes: Vec<&[u8]> = body.as_bytes().chunks(1).collect();
                assert_eq!(redacted(&bytes, &[TOKEN], false), expected);
            }
        }
    }

    #[test]
    fn the_longest_secret_wins() {
        let secrets = ["token-1", "token-1-longer"];
        let body: [&[u8]; 2] = [b"token-1", b"-longer token-1-long token-1"];
        assert_eq!(
            redacted(&body, &secrets, false),
            "[redacted] [redacted]-long [redacted]"
        );
    }

    #[test]
    fn many_ways_to_read_a_secret_do_not_add_up() {
        let secret = "\\".repeat(40);
        assert_eq!(redacted(&[&[b'\\'; 80]], &[&secret], false), "[redacted]");
    }

    #[test]
    fn nothing_waits_longer_than_a_possible_secret() {
        let mut redactor = Redactor::new([b"token-marker".to_vec()], true);
        assert_eq!(redactor.pass(b"data: {}\n\n"), b"data: {}\n\n");
        assert_eq!(redactor.pass(b"data: tok"), b"data: ");
        assert_eq!(redactor.pass(b"yo\n\n"), b"tokyo\n\n");
    }

    #[test]
    fn a_value_that_looks_like_data_only_counts_in_an_error() {
        for (value, is_kept) in [("acme", true), ("1234567890", true), ("acme-key", false)] {
            let body = format!("is {value}");
            let answer = redacted(&[body.as_bytes()], &[value], true);
            assert_eq!(answer == body, is_kept, "{value}");
            let error = redacted(&[body.as_bytes()], &[value], false);
            assert_eq!(error, "is [redacted]");
        }
        assert_eq!(redacted(&[b"extra"], &["x"], false), "extra");
    }

    #[test]
    fn a_header_and_a_url_give_away_their_parts() {
        let texts = |parts: Vec<Vec<u8>>| -> Vec<String> {
            let parts = parts
                .into_iter()
                .map(|part| String::from_utf8(part).unwrap());
            parts
                .filter(|part| part.len() >= SHORTEST_IN_ERRORS)
                .collect()
        };
        let header = |value: &str| texts(in_header(value.as_bytes()));
        assert_eq!(header(" the-key "), ["the-key"]);
        assert_eq!(header("Bearer  abcd="), ["Bearer  abcd=", "abcd"]);
        let basic = "dXNlcjpwYXNzOndvcmQ";
        assert_eq!(
            header(&format!("basic {basic}="))[1..],
            [basic, "pass:word", basic]
        );
        let only_user = STANDARD_NO_PAD.encode("api-key:x");
        assert_eq!(
            header(&format!("Basic {only_user}"))[1..],
            [&only_user, "api-key", &only_user]
        );

        let url = "https://user:pass%3Aword@h.dev/s/secret0123456789secret/mcp?key=a%2Fkey";
        let url = Url::parse(url).unwrap();
        let always = ["pass:word", basic, "secret0123456789secret"];
        assert_eq!(texts(in_url(&url, true)), always);
        assert_eq!(texts(in_url(&url, false))[3..], ["a/key"]);
        let plain = Url::parse("https://h.dev/mcp").unwrap();
        assert!(texts(in_url(&plain, false)).is_empty());
    }
}
