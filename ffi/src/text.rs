//! An open text, apart from any editor showing it: the text and its
//! history, kept by appending to its file, and taking other replicas'
//! edits as they come. A host holds one per open text, saves it, syncs it,
//! and hands it to [`CalamusEditor::attach`] to show it: the editor then
//! edits this text itself, not a copy, so what another replica sends shows
//! in the editor at once, and what's typed is in what's saved.
//!
//! [`CalamusEditor::attach`]: crate::CalamusEditor::attach

use std::sync::{Arc, Mutex, MutexGuard};

use calamus::Buffer;

use crate::error::{CalamusError, Result};

/// One open text.
#[derive(uniffi::Object)]
pub struct CalamusText {
    open: Mutex<Open>,
    /// How many of the history's bytes were good when it was opened: a
    /// save cut off by a crash leaves bytes after them, and the file must
    /// be cut back to them before anything's appended.
    good: u64,
}

/// The text, alone or with editors showing it.
pub(crate) enum Open {
    Alone(Box<Buffer>),
    /// An editor has it: the buffer is the editor's, while `views` editors
    /// are attached.
    Shown { editor: Box<calamus::Editor>, views: usize },
    /// Between the two, for a moment, never seen outside a call.
    Moving,
}

impl CalamusText {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Open> {
        // A panic while the lock was held leaves the text as it was;
        // carrying on beats poisoning every later call.
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Open {
    fn text(&self) -> String {
        match self {
            Open::Alone(b) => b.read(0, b.len()).map(|s| s.text.to_string()).unwrap_or_default(),
            Open::Shown { editor, .. } => editor.text().to_string(),
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }
}

#[uniffi::export]
impl CalamusText {
    /// A text with no history yet, holding `text` (where the host kept
    /// its words before it had a history, or nothing), to be edited by
    /// `writer`: a name no other replica of any text uses (the host's
    /// person, and something of this opening's own). The words are set up,
    /// not typed: not the writer's to undo.
    #[uniffi::constructor]
    pub fn new(writer: String, text: String) -> Arc<Self> {
        let mut buffer = Buffer::with_writer(&writer);
        if !text.is_empty() {
            buffer.begin(calamus::buffer::step::SETUP, false);
            buffer.insert(0, &text).expect("the start of an empty buffer");
            buffer.end();
        }
        Arc::new(CalamusText { open: Mutex::new(Open::Alone(Box::new(buffer))), good: 0 })
    }

    /// A text from its file (its history), to be edited by `writer` (as
    /// for [`CalamusText::new`]). The file is the text: nothing is brought
    /// to text kept anywhere else.
    #[uniffi::constructor]
    pub fn open(history: Vec<u8>, writer: String) -> Result<Arc<Self>> {
        let (buffer, good) = Buffer::open_to_append(&writer, &history)
            .ok_or_else(|| CalamusError::Invalid("not a text's history".into()))?;
        Ok(Arc::new(CalamusText { open: Mutex::new(Open::Alone(Box::new(buffer))), good: good as u64 }))
    }

    /// How many of the file's bytes were good when it was opened. If
    /// fewer than the file holds, a save was cut off: cut the file back to
    /// this many before appending to it.
    pub fn good_bytes(&self) -> u64 {
        self.good
    }

    /// The text as it is now.
    pub fn text(&self) -> String {
        self.lock().text()
    }

    /// What to append to the text's file: its history since the last
    /// append (or since it was opened), and with `snapshot` the text as it
    /// is now. Without one a save costs only what changed; take one now and
    /// then (when the text is closed, say) so opening stays quick. A text
    /// that has no file yet gives a whole one.
    pub fn append(&self, snapshot: bool) -> Vec<u8> {
        match &mut *self.lock() {
            Open::Alone(b) => b.append(snapshot),
            Open::Shown { editor, .. } => editor.append(snapshot),
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }

    /// The whole history, as one new file: for writing the file again
    /// when appending has made it long (each snapshot stays in it).
    pub fn history(&self) -> Vec<u8> {
        match &mut *self.lock() {
            Open::Alone(b) => b.history(),
            Open::Shown { editor, .. } => editor.history(),
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }

    /// The strokes on the text, as bytes: what `CalamusEditor.ink` gives,
    /// for what reads them outside the history (a copy beside it). Strokes
    /// whose text is gone aren't in it.
    pub fn ink(&self) -> Vec<u8> {
        match &*self.lock() {
            Open::Alone(b) => calamus::editor::ink_of(b),
            Open::Shown { editor, .. } => editor.ink(),
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }

    /// How many strokes the text has (whose text is there).
    pub fn strokes(&self) -> u32 {
        match &*self.lock() {
            Open::Alone(b) => calamus::editor::stroke_count_of(b) as u32,
            Open::Shown { editor, .. } => editor.stroke_count() as u32,
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }

    /// What this replica has, for another to answer with what it lacks.
    pub fn hello(&self) -> Vec<u8> {
        match &*self.lock() {
            Open::Alone(b) => b.hello(),
            Open::Shown { editor, .. } => editor.hello(),
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }

    /// Takes a message from another replica (its hello, or its edits):
    /// what to send back to it. Its edits show at once in an editor that
    /// has the text, carrying the cursor with the text around it, and are
    /// never the writer's to undo.
    pub fn receive(&self, message: Vec<u8>) -> Result<Vec<Vec<u8>>> {
        let reply = match &mut *self.lock() {
            Open::Alone(b) => b.receive(&message).map(|(reply, _)| reply),
            Open::Shown { editor, .. } => editor.receive(&message),
            Open::Moving => unreachable!("never seen outside a call"),
        };
        reply.map_err(|e| CalamusError::Invalid(e.to_string()))
    }
}

impl CalamusText {
    /// An editor takes the text up: the buffer becomes the editor's, or a
    /// second editor shares the one already showing it.
    pub(crate) fn show(&self, make: impl FnOnce(Buffer) -> calamus::Editor) {
        let mut open = self.lock();
        match std::mem::replace(&mut *open, Open::Moving) {
            Open::Alone(b) => *open = Open::Shown { editor: Box::new(make(*b)), views: 1 },
            Open::Shown { editor, views } => *open = Open::Shown { editor, views: views + 1 },
            Open::Moving => unreachable!("never seen outside a call"),
        }
    }

    /// An editor lets the text go: with no other showing it, the buffer
    /// is the text's again, with what was typed in it.
    pub(crate) fn hide(&self) {
        let mut open = self.lock();
        match std::mem::replace(&mut *open, Open::Moving) {
            Open::Shown { editor, views } if views > 1 => *open = Open::Shown { editor, views: views - 1 },
            Open::Shown { editor, .. } => *open = Open::Alone(Box::new(editor.into_buffer())),
            other => *open = other,
        }
    }
}
