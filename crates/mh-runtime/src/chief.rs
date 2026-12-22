use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mh_core::{DomainError, Sender};
use mh_protocol::chat::{Audio, Command, Event, Message, Role, State};
use mh_protocol::{AgentId, MessageId, UnixMs};
use serde_json::json;
use tokio::sync::{mpsc, oneshot, watch};

use crate::acp::ProviderError;
use crate::context::{self, Speaker, chief_system};
use crate::conversation::{Conversation, Input, Need};
use crate::oneshot::OneShots;
use crate::session::{End, Step, Wish, scratch, stopped};
use crate::{CHIEF, Runtime, internal, lock, now_ms, unique};

const TRANSCRIBE: &str =
    "Transcribe this voice note word for word in its own language. Reply with the transcript only.";

pub(crate) struct Voice {
    mime: String,
    data: String,
}

impl Voice {
    pub(crate) fn new(mime: String, data: String) -> Result<Self, DomainError> {
        STANDARD
            .decode(&data)
            .map_err(|error| DomainError::Invalid(format!("la nota de voz: {error}")))?;
        Ok(Self { mime, data })
    }
}

enum Ask {
    Say {
        epoch: u64,
        id: MessageId,
        voice: Option<Voice>,
    },
    Again {
        epoch: u64,
        id: MessageId,
        dropped: Vec<MessageId>,
    },
    Continue,
}

#[derive(Default)]
struct Reply {
    epoch: u64,
    active: bool,
    message: Option<Message>,
}

pub(crate) struct Chief {
    inbox: mpsc::UnboundedSender<Ask>,
    waiting: Mutex<Option<mpsc::UnboundedReceiver<Ask>>>,
    stop: watch::Sender<u64>,
    reply: Mutex<Reply>,
}

impl Default for Chief {
    fn default() -> Self {
        let (inbox, waiting) = mpsc::unbounded_channel();
        Self {
            inbox,
            waiting: Mutex::new(Some(waiting)),
            stop: watch::Sender::new(0),
            reply: Mutex::default(),
        }
    }
}

fn message(role: Role, text: String) -> Message {
    Message {
        id: unique("m"),
        role,
        text,
        at: now_ms(),
        routed: Vec::new(),
        reply_to: None,
        audio: None,
        error: None,
    }
}

fn find<'a>(chat: &'a State, id: &str) -> Result<(usize, &'a Message), DomainError> {
    chat.messages
        .iter()
        .enumerate()
        .find(|(_, message)| message.id == id)
        .ok_or_else(|| DomainError::NotFound(format!("el mensaje {id}")))
}

fn prompt_text(chat: &State, message: &Message, chief: &str) -> String {
    let quoted = message
        .reply_to
        .as_ref()
        .and_then(|id| chat.messages.iter().find(|m| m.id == *id));
    match quoted {
        Some(quoted) => {
            let author = match quoted.role {
                Role::Owner => "Owner",
                Role::Chief => chief,
            };
            let quote = context::reply_quote(author, &quoted.text);
            format!("{quote}\n\n{}", message.text)
        }
        None => message.text.clone(),
    }
}

impl Runtime {
    fn emit_chat(&self, event: Event) {
        self.host.ctx.hub.emit(mh_protocol::Event::Chat(event));
    }

    pub(crate) fn owner_spoke_since(&self, at: UnixMs) -> bool {
        let messages = self.host.ctx.hub.snapshot().chat.messages;
        let mut spoken = messages.iter().filter(|m| m.role == Role::Owner);
        spoken.any(|m| m.at >= at)
    }

    pub(crate) fn chat(&self, sender: &Sender, command: Command) -> Result<(), DomainError> {
        if *sender != Sender::Owner {
            return Err(DomainError::Invalid(
                "only the owner writes in the chat".to_owned(),
            ));
        }
        let chat = self.host.ctx.hub.snapshot().chat;
        match command {
            Command::Send { text, reply_to } => {
                if text.trim().is_empty() {
                    return Err(DomainError::Invalid("el mensaje está vacío".to_owned()));
                }
                self.say(
                    Message {
                        reply_to,
                        ..message(Role::Owner, text)
                    },
                    None,
                )
            }
            Command::SendAudio {
                mime,
                data_b64,
                duration_ms,
                reply_to,
            } => {
                let voice = Voice::new(mime, data_b64)?;
                self.say(
                    Message {
                        reply_to,
                        audio: Some(Audio {
                            duration_ms,
                            transcript: None,
                        }),
                        ..message(Role::Owner, String::new())
                    },
                    Some(voice),
                )
            }
            Command::Edit { id, text } => {
                let (at, edited) = find(&chat, &id)?;
                if edited.role != Role::Owner || text.trim().is_empty() {
                    return Err(DomainError::Invalid(
                        "solo se edita un mensaje tuyo y con texto".to_owned(),
                    ));
                }
                let edited = Message {
                    text,
                    at: now_ms(),
                    audio: None,
                    ..edited.clone()
                };
                self.again(&chat, at + 1, edited)
            }
            Command::Regenerate { id } => {
                let (at, _) = find(&chat, &id)?;
                let asked = chat.messages[..at]
                    .iter()
                    .rposition(|m| m.role == Role::Owner)
                    .ok_or_else(|| {
                        DomainError::Invalid(
                            "esa respuesta no tiene un mensaje tuyo antes".to_owned(),
                        )
                    })?;
                self.again(&chat, asked + 1, chat.messages[asked].clone())
            }
            Command::Stop => {
                self.interrupt(&mut lock(&self.chief.reply));
                Ok(())
            }
        }
    }

    fn say(&self, message: Message, voice: Option<Voice>) -> Result<(), DomainError> {
        let epoch = *self.chief.stop.borrow();
        let id = message.id.clone();
        self.emit_chat(Event::MessageUpserted(message));
        self.emit_chat(Event::ChiefBusy(true));
        self.ask(Ask::Say { epoch, id, voice })
    }

    fn again(&self, chat: &State, from: usize, asked: Message) -> Result<(), DomainError> {
        let id = asked.id.clone();
        let later = chat.messages[from..].iter().map(|m| m.id.clone());
        let dropped = std::iter::once(id.clone()).chain(later).collect();
        let epoch = {
            let mut reply = lock(&self.chief.reply);
            let epoch = self.interrupt(&mut reply);
            for later in &chat.messages[from..] {
                self.emit_chat(Event::MessageRemoved {
                    id: later.id.clone(),
                });
            }
            self.emit_chat(Event::MessageUpserted(asked));
            epoch
        };
        self.emit_chat(Event::ChiefBusy(true));
        self.ask(Ask::Again { epoch, id, dropped })
    }

    fn ask(&self, ask: Ask) -> Result<(), DomainError> {
        self.chief
            .inbox
            .send(ask)
            .map_err(|_| internal("el Chief no está en marcha"))
    }

    fn interrupt(&self, reply: &mut Reply) -> u64 {
        reply.epoch += 1;
        reply.message = None;
        self.chief.stop.send_replace(reply.epoch);
        reply.epoch
    }

    pub(crate) fn routed(&self, agent: &AgentId) {
        let mut reply = lock(&self.chief.reply);
        if reply.message.is_none() && !reply.active {
            let chat = self.host.ctx.hub.snapshot().chat;
            let last = chat.messages.into_iter().rfind(|m| m.role == Role::Chief);
            let mut last = last.unwrap_or_else(|| message(Role::Chief, String::new()));
            last.routed.push(agent.clone());
            self.emit_chat(Event::MessageUpserted(last));
            return;
        }
        let live = reply
            .message
            .get_or_insert_with(|| message(Role::Chief, String::new()));
        live.routed.push(agent.clone());
        self.emit_chat(Event::MessageUpserted(live.clone()));
    }

    fn write(&self, epoch: u64, text: &str) {
        let mut reply = lock(&self.chief.reply);
        if reply.epoch != epoch {
            return;
        }
        match &mut reply.message {
            Some(live) => {
                live.text.push_str(text);
                self.emit_chat(Event::TextAppended {
                    id: live.id.clone(),
                    text: text.to_owned(),
                });
            }
            None => {
                let live = message(Role::Chief, text.trim_start().to_owned());
                self.emit_chat(Event::MessageUpserted(live.clone()));
                reply.message = Some(live);
            }
        }
    }

    fn finish(&self, epoch: u64, result: Result<End, ProviderError>) {
        let mut reply = lock(&self.chief.reply);
        reply.active = false;
        let live = reply.message.take();
        if reply.epoch != epoch {
            return;
        }
        let error = match result {
            Ok(End::Cancelled) => return,
            Ok(End::Done) if live.is_some() => None,
            Ok(End::Done) => Some("el proveedor no devolvió respuesta".to_owned()),
            Err(error) => Some(error.visible()),
        };
        let live = live.unwrap_or_else(|| message(Role::Chief, String::new()));
        self.emit_chat(Event::MessageUpserted(Message { error, ..live }));
    }

    pub(crate) fn start_chief(self: Arc<Self>) -> Result<(), DomainError> {
        let Some(waiting) = lock(&self.chief.waiting).take() else {
            return Ok(());
        };
        let conversation = Conversation::open(self.host.clone(), CHIEF).map_err(internal)?;
        let chat = self.host.ctx.hub.snapshot().chat;
        if conversation.interrupted() {
            self.ask(Ask::Continue)?;
        }
        if chat.chief_busy {
            let heard = |m: &Message| conversation.thread.lines.iter().any(|l| l.id == m.id);
            let answered = chat
                .messages
                .iter()
                .rposition(heard)
                .or_else(|| chat.messages.iter().rposition(|m| m.role == Role::Chief))
                .map_or(0, |at| at + 1);
            let unheard = chat.messages[answered..].iter();
            for asked in unheard.filter(|m| m.role == Role::Owner) {
                self.ask(Ask::Say {
                    epoch: 0,
                    id: asked.id.clone(),
                    voice: None,
                })?;
            }
            if waiting.is_empty() {
                self.emit_chat(Event::ChiefBusy(false));
            }
        }
        let host = self.host.clone();
        host.spawn(self.lead(conversation, waiting));
        Ok(())
    }

    async fn lead(
        self: Arc<Self>,
        mut conversation: Conversation,
        mut inbox: mpsc::UnboundedReceiver<Ask>,
    ) {
        loop {
            let ask = tokio::select! {
                ask = inbox.recv() => ask,
                never = conversation.rest() => match never {},
            };
            let Some(ask) = ask else {
                return;
            };
            self.emit_chat(Event::ChiefBusy(true));
            self.answer(&mut conversation, ask).await;
            if inbox.is_empty() {
                self.emit_chat(Event::ChiefBusy(false));
            }
        }
    }

    async fn answer(&self, conversation: &mut Conversation, ask: Ask) {
        let mut stop = self.chief.stop.subscribe();
        let current = *stop.borrow_and_update();
        let epoch = match &ask {
            Ask::Say { epoch, .. } | Ask::Again { epoch, .. } => *epoch,
            Ask::Continue => current,
        };
        let mut cut_short = false;
        {
            let mut reply = lock(&self.chief.reply);
            if reply.epoch != epoch {
                return;
            }
            reply.active = true;
            if matches!(ask, Ask::Continue) {
                let chat = self.host.ctx.hub.snapshot().chat;
                reply.message = chat
                    .messages
                    .into_iter()
                    .last()
                    .filter(|m| m.role == Role::Chief);
                cut_short = reply.message.as_ref().is_some_and(|m| !m.text.is_empty());
            }
        }
        let result = self
            .reply_to(conversation, ask, epoch, cut_short, &mut stop)
            .await;
        self.finish(epoch, result);
    }

    async fn reply_to(
        &self,
        conversation: &mut Conversation,
        ask: Ask,
        epoch: u64,
        mut cut_short: bool,
        stop: &mut watch::Receiver<u64>,
    ) -> Result<End, ProviderError> {
        let input = match ask {
            Ask::Continue => Input::Continue,
            Ask::Say { id, voice, .. } => {
                if let Some(voice) = voice {
                    tokio::select! {
                        biased;
                        () = stopped(stop) => return Ok(End::Cancelled),
                        heard = self.hear(&id, voice) => heard?,
                    }
                }
                self.input(id)?
            }
            Ask::Again { id, dropped, .. } => {
                conversation.rewind(&dropped)?;
                self.input(id)?
            }
        };
        let need = self.chief_need()?;
        let provider = need.provider.clone();
        let mut on = |step: Step<'_>| match step {
            Step::Text { text, .. } => {
                if std::mem::take(&mut cut_short) {
                    self.write(epoch, "\n\n");
                }
                self.write(epoch, text);
            }
            Step::Quota(status) => self.observe_quota(&provider, status),
            _ => {}
        };
        let turn = conversation.turn(need, input, stop, &mut on).await?;
        Ok(turn.end)
    }

    fn input(&self, id: MessageId) -> Result<Input, ProviderError> {
        let state = self.host.ctx.hub.snapshot();
        let asked = state.chat.messages.iter().find(|m| m.id == id);
        let asked =
            asked.ok_or_else(|| ProviderError::Setup("el mensaje ya no existe".to_owned()))?;
        if asked.text.trim().is_empty() {
            return Err(ProviderError::Setup(
                "la nota de voz no tiene transcripción; grábala otra vez".to_owned(),
            ));
        }
        Ok(Input::Say {
            text: prompt_text(&state.chat, asked, &state.settings.chief.name),
            speaker: Speaker::Owner,
            id,
        })
    }

    fn chief_need(&self) -> Result<Need, ProviderError> {
        let settings = self.host.settings();
        let provider = self.host.default_provider();
        let cwd = scratch(&self.host.ctx.data_dir, CHIEF)
            .map_err(|error| ProviderError::Setup(error.to_string()))?;
        Ok(Need {
            model: self.host.default_model(&provider),
            provider,
            cwd,
            system: chief_system(&settings)?,
        })
    }

    async fn hear(&self, id: &str, voice: Voice) -> Result<(), ProviderError> {
        let transcript = self.transcribe(voice).await?;
        let chat = self.host.ctx.hub.snapshot().chat;
        if let Some(asked) = chat.messages.into_iter().find(|m| m.id == id) {
            let audio = asked.audio.map(|audio| Audio {
                transcript: Some(transcript.clone()),
                ..audio
            });
            self.emit_chat(Event::MessageUpserted(Message {
                text: transcript,
                audio,
                ..asked
            }));
        }
        Ok(())
    }

    pub(crate) async fn listen(self: &Arc<Self>, voice: Voice) -> Result<String, DomainError> {
        let (heard, transcript) = oneshot::channel();
        let runtime = self.clone();
        self.host.spawn(async move {
            let limit = runtime.host.options.voice_timeout;
            let late = |_| {
                Err(ProviderError::Setup(
                    "the voice note took too long".to_owned(),
                ))
            };
            let transcript = tokio::time::timeout(limit, runtime.transcribe(voice)).await;
            let _ = heard.send(transcript.unwrap_or_else(late));
        });
        let transcript = transcript.await.unwrap_or(Err(ProviderError::Stopped));
        transcript.map_err(|error| DomainError::Invalid(error.visible()))
    }

    async fn transcribe(&self, voice: Voice) -> Result<String, ProviderError> {
        let blocks = json!([
            { "type": "audio", "mimeType": voice.mime, "data": voice.data },
            { "type": "text", "text": TRANSCRIBE },
        ]);
        for provider in self.listeners().await {
            let mut listener = OneShots::on(self.host.clone())
                .open(&provider, Wish::Model(""))
                .await?;
            if !listener.session().audio {
                listener.close().await;
                continue;
            }
            let transcript = listener.ask_blocks(blocks).await?;
            listener.close().await;
            return match transcript.trim() {
                "" => Err(ProviderError::Setup(
                    "no se entendió la nota de voz".to_owned(),
                )),
                transcript => Ok(transcript.to_owned()),
            };
        }
        Err(ProviderError::Setup(
            "ningún proveedor activo transcribe audio".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_quotes_the_message_it_answers() {
        let quoted = Message {
            id: "m1".to_owned(),
            ..message(Role::Chief, "Quita el paso   de empresa.".to_owned())
        };
        let asked = Message {
            reply_to: Some("m1".to_owned()),
            ..message(Role::Owner, "¿Por qué?".to_owned())
        };
        let chat = State {
            messages: vec![quoted],
            chief_busy: false,
        };
        assert_eq!(
            prompt_text(&chat, &asked, "Chief"),
            "[Replying to Chief: \"Quita el paso de empresa.\"]\n\n¿Por qué?"
        );
        let plain = message(Role::Owner, "hola".to_owned());
        assert_eq!(prompt_text(&chat, &plain, "Chief"), "hola");
    }
}
