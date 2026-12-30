use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use mh_protocol::MessageId;
use rune::{TextEdit, Tx};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::chat::Editing;
use super::{composer, texts};
use crate::app::AppState;

const WRITE_EVERY: f64 = 1.0;

#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Draft {
    text: String,
    #[serde(default)]
    tokens: Vec<(usize, usize)>,
    reply_to: Option<MessageId>,
    edit: Option<Edit>,
}

#[derive(PartialEq, Serialize, Deserialize)]
struct Edit {
    id: MessageId,
    text: String,
}

impl Draft {
    fn matches(&self, s: &AppState) -> bool {
        if self.text != s.shell.composer.text || self.reply_to != s.shell.reply_to {
            return false;
        }
        let edit_matches = match (&self.edit, &s.shell.editing) {
            (None, None) => true,
            (Some(a), Some(b)) => a.id == b.id && a.text == b.draft.text,
            _ => false,
        };
        if !edit_matches {
            return false;
        }
        let mut pills = s.shell.composer.pills();
        for &(start, end) in &self.tokens {
            let Some((range, _)) = pills.next() else {
                return false;
            };
            if range.start != start || range.end != end {
                return false;
            }
        }
        pills.next().is_none()
    }

    fn of(s: &AppState) -> Self {
        Self {
            text: s.shell.composer.text.clone(),
            tokens: s
                .shell
                .composer
                .pills()
                .map(|(range, _)| (range.start, range.end))
                .collect(),
            reply_to: s.shell.reply_to.clone(),
            edit: s.shell.editing.as_ref().map(|editing| Edit {
                id: editing.id.clone(),
                text: editing.draft.text.clone(),
            }),
        }
    }

    fn composer(&self) -> TextEdit {
        let mut edit = TextEdit::new(self.text.clone());
        for &(start, end) in &self.tokens {
            if let Some(token) = self.text.get(start..end) {
                edit.replace_with_pill(start..end, token.trim_start_matches('#'), token);
            }
        }
        if edit.text != self.text {
            edit = TextEdit::new(self.text.clone());
        }
        edit.set_caret(self.text.len());
        edit.clear_history();
        edit
    }

    fn finishes_part_of(&self, saved: &Self) -> bool {
        (self.text.is_empty() && !saved.text.is_empty())
            || (self.reply_to.is_none() && saved.reply_to.is_some())
            || (self.edit.is_none() && saved.edit.is_some())
    }
}

#[derive(Default)]
pub struct DraftFile {
    path: Option<PathBuf>,
    saved: Draft,
    next_write: f64,
    failing: bool,
}

pub fn open(s: &mut AppState, folder: &Path, tx: &mut Tx) {
    let path = folder.join("draft.json");
    match read::<Draft>(&path) {
        Ok(draft) => {
            let returned = std::mem::replace(&mut s.shell.composer, draft.composer());
            composer::add_below(&mut s.shell.composer, &returned.text);
            s.shell.reply_to = s.shell.reply_to.take().or(draft.reply_to.clone());
            if let Some(edit) = draft.edit.as_ref().filter(|_| s.shell.editing.is_none()) {
                s.shell.editing = Some(Editing::new(edit.id.clone(), edit.text.clone()));
            }
            s.shell.draft.saved = draft;
        }
        Err(error) => {
            let notice = texts::unreadable_draft(s.lang(), &error.to_string());
            s.notify(notice, tx);
        }
    }
    s.shell.draft.path = Some(path);
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let file = &s.shell.draft;
    if file.path.is_none() {
        return false;
    }
    if file.saved.matches(s) {
        return false;
    }
    let draft = Draft::of(s);
    if draft == file.saved {
        return false;
    }
    let is_urgent = !file.failing && draft.finishes_part_of(&file.saved);
    if !is_urgent && tx.clock() < file.next_write {
        tx.wake_at_key(crate::app::WAKE_DRAFT, file.next_write);
        return false;
    }
    keep(s, tx);
    let file = &s.shell.draft;
    if file.failing {
        tx.wake_at_key(crate::app::WAKE_DRAFT, file.next_write);
    } else {
        tx.cancel_wake(crate::app::WAKE_DRAFT);
    }
    file.failing
}

pub fn keep(s: &mut AppState, tx: &mut Tx) {
    let draft = Draft::of(s);
    if draft == s.shell.draft.saved {
        return;
    }
    let Some(path) = &s.shell.draft.path else {
        return;
    };
    let kept = if draft == Draft::default() {
        remove(path)
    } else {
        write(path, &draft)
    };
    let file = &mut s.shell.draft;
    file.next_write = tx.clock() + WRITE_EVERY;
    let was_failing = std::mem::replace(&mut file.failing, kept.is_err());
    match kept {
        Ok(()) => file.saved = draft,
        Err(error) if !was_failing => {
            let notice = texts::unsaved_draft(s.lang(), &error.to_string());
            s.notify(notice, tx);
        }
        Err(_) => {}
    }
}

pub fn read<T: Default + DeserializeOwned>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

pub fn write(path: &Path, content: &impl Serialize) -> io::Result<()> {
    let staged = path.with_extension("staged");
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&staged)?
        .write_all(&serde_json::to_vec(content)?)?;
    fs::rename(&staged, path)
}

pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use rune::{Env, Key, KeyEvent, Mods, QuitReason, Runtime};

    use super::*;

    fn drafting(folder: &Path) -> Runtime<AppState> {
        let mut state = AppState::demo();
        state.nav.bots_v2 = false;
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|s, tx| open(s, folder, tx));
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<AppState>, key: Key) {
        rt.click(composer::COMPOSER);
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }

    fn type_in(rt: &mut Runtime<AppState>, text: &str) {
        press(rt, Key::Text(text.into()));
    }

    fn wait_for_wake(rt: &mut Runtime<AppState>) {
        let due = rt.wake_deadline().expect("a wake is set");
        assert!((due - rt.state.shell.draft.next_write).abs() < 1e-3);
        rt.frame(WRITE_EVERY);
    }

    fn on_disk(folder: &Path) -> String {
        read::<Draft>(&folder.join("draft.json")).unwrap().text
    }

    fn edit_on_disk(folder: &Path) -> Option<String> {
        let draft: Draft = read(&folder.join("draft.json")).unwrap();
        draft.edit.map(|edit| edit.text)
    }

    fn start_editing(rt: &mut Runtime<AppState>, id: &str, text: &str) {
        rt.update(|s, _| s.shell.editing = Some(Editing::new(id.into(), text.into())));
        rt.frame(0.0);
    }

    #[test]
    fn typing_is_written_at_most_once_per_second() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        type_in(&mut rt, "#kinal-web");
        assert_eq!(on_disk(dir.path()), "#kinal-web");
        type_in(&mut rt, " revisa");
        assert_eq!(on_disk(dir.path()), "#kinal-web");
        wait_for_wake(&mut rt);
        assert_eq!(on_disk(dir.path()), "#kinal-web revisa");

        let file = fs::metadata(dir.path().join("draft.json")).unwrap();
        assert_eq!(file.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_draft_comes_back_with_its_reply_and_the_caret_at_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        rt.update(|s, _| s.shell.reply_to = Some("m2".into()));
        type_in(&mut rt, "sigue");
        rt.request_quit(QuitReason::User);

        let mut rt = drafting(dir.path());
        assert!(rt.find("reply-strip").is_some());
        rt.update(|_, tx| tx.focus(composer::COMPOSER, false));
        rt.frame(0.0);
        rt.key(KeyEvent {
            key: Key::Text(" con eso".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.shell.composer.text, "sigue con eso");
    }

    #[test]
    fn a_draft_saved_before_change_requests_were_kept_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let saved = r#"{"text":"hola","reply_to":null,"edit":null}"#;
        fs::write(dir.path().join("draft.json"), saved).unwrap();
        let rt = drafting(dir.path());
        assert_eq!(rt.state.shell.composer.text, "hola");
    }

    #[test]
    fn a_chosen_folder_is_still_one_piece_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        type_in(&mut rt, "revisa ");
        rt.update(|s, _| {
            let edit = &mut s.shell.composer;
            edit.insert_pill("kinal-web", "#kinal-web");
        });
        rt.request_quit(QuitReason::User);

        let rt = drafting(dir.path());
        let composer = &rt.state.shell.composer;
        assert_eq!(composer.text, "revisa #kinal-web");
        let tokens: Vec<_> = composer.pills().collect();
        assert_eq!(tokens, [(7..17, "kinal-web")]);
        assert!(!composer.has_history());
    }

    #[test]
    fn a_draft_keeps_its_text_without_tokens_or_with_wrong_ones() {
        let dir = tempfile::tempdir().unwrap();
        for tokens in [
            "",
            r#","tokens":[[0,10],[5,10]]"#,
            r#","tokens":[[8,99],[9,2]]"#,
        ] {
            let saved = format!(r##"{{"text":"#kinal-web hoy","reply_to":null{tokens}}}"##);
            fs::write(dir.path().join("draft.json"), saved).unwrap();
            let rt = drafting(dir.path());
            assert_eq!(rt.state.shell.composer.text, "#kinal-web hoy", "{tokens}");
            assert_eq!(rt.state.shell.composer.pills().count(), 0, "{tokens}");
            assert!(rt.state.toasts.last().is_none());
        }
    }

    #[test]
    fn quitting_saves_the_last_words() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        type_in(&mut rt, "uno");
        type_in(&mut rt, " dos");
        rt.request_quit(QuitReason::User);
        assert_eq!(on_disk(dir.path()), "uno dos");
    }

    #[test]
    fn sending_removes_the_saved_draft_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        type_in(&mut rt, "hola");
        press(&mut rt, Key::Enter);
        assert!(!dir.path().join("draft.json").exists());
    }

    #[test]
    fn an_open_edit_comes_back_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        start_editing(&mut rt, "m1", "Lanza solo el checkout");
        assert_eq!(edit_on_disk(dir.path()).unwrap(), "Lanza solo el checkout");
        drop(rt);

        let mut rt = drafting(dir.path());
        assert!(rt.find("msg-edit-input").is_some());
        let editing = rt.state.shell.editing.as_ref().unwrap();
        assert_eq!(editing.draft.text, "Lanza solo el checkout");
        rt.click("msg-edit-save");
        rt.frame(0.0);
        assert!(!dir.path().join("draft.json").exists());
    }

    #[test]
    fn what_was_sent_leaves_the_file_at_once_while_an_edit_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        type_in(&mut rt, "hola");
        start_editing(&mut rt, "m1", "otra cosa");
        press(&mut rt, Key::Enter);
        assert_eq!(on_disk(dir.path()), "");
        assert_eq!(edit_on_disk(dir.path()).unwrap(), "otra cosa");
    }

    #[test]
    fn a_cancelled_reply_leaves_the_file_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        rt.update(|s, _| s.shell.reply_to = Some("m2".into()));
        rt.frame(0.0);
        assert!(dir.path().join("draft.json").exists());
        rt.click("reply-close");
        rt.frame(0.0);
        assert!(!dir.path().join("draft.json").exists());
    }

    #[test]
    fn an_edit_of_a_removed_message_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = drafting(dir.path());
        start_editing(&mut rt, "m1", "otra cosa");
        rt.update(|s, _| s.edit_offline(|w| w.chat.messages.retain(|m| m.id != "m1")));
        rt.frame(0.0);
        assert!(rt.state.shell.editing.is_none());
        assert!(!dir.path().join("draft.json").exists());
    }

    #[test]
    fn an_unreadable_draft_is_reported_and_replaced() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("draft.json"), "{\"text").unwrap();
        let mut rt = drafting(dir.path());
        let toast = std::mem::take(&mut rt.state.toasts);
        let toast = &toast.last().unwrap().text;
        assert!(toast.starts_with("The draft could not be read"), "{toast}");
        type_in(&mut rt, "hola");
        assert_eq!(on_disk(dir.path()), "hola");
    }

    #[test]
    fn a_draft_that_cannot_be_saved_is_reported_once_and_retried() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("missing");
        let mut rt = drafting(&folder);
        type_in(&mut rt, "uno");
        let toast = std::mem::take(&mut rt.state.toasts);
        let toast = &toast.last().unwrap().text;
        assert!(toast.starts_with("The draft could not be saved"), "{toast}");
        wait_for_wake(&mut rt);
        assert!(rt.state.toasts.last().is_none());

        fs::create_dir(&folder).unwrap();
        wait_for_wake(&mut rt);
        assert_eq!(on_disk(&folder), "uno");
        press(&mut rt, Key::Enter);
        assert!(!folder.join("draft.json").exists());
    }
}
