//! Reads the four pictures' files on a thread of their own, a strip of whole rows at a time, and
//! hands the strips on in order. No more than two strips wait to be taken, so that no picture is
//! ever whole in memory. Dropping the [`Delivery`] ends the reading.

use std::{
    fmt,
    fs::File,
    io::{self, Read},
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    thread,
};

use bevy::{asset::AssetId, image::Image};
use sha2::{Digest, Sha256};

use super::index::Slot;

/// One strip waits in the channel, and the reader holds the next one until there is room.
const STRIPS_IN_THE_CHANNEL: usize = 1;

/// A picture's file and what it must hold.
pub(super) struct PictureFile {
    pub(super) slot: Slot,
    /// Points a side.
    pub(super) side: u32,
    pub(super) sha256: String,
}

impl PictureFile {
    fn row_bytes(&self) -> usize {
        self.side as usize * self.slot.point_bytes() as usize
    }

    fn bytes(&self) -> u64 {
        u64::from(self.side) * self.row_bytes() as u64
    }

    /// The whole rows that fit into `strip_bytes`, and at least one.
    fn rows_in_a_strip(&self, strip_bytes: usize) -> u32 {
        (strip_bytes / self.row_bytes()).clamp(1, self.side as usize) as u32
    }
}

/// Whole rows of one picture.
pub(super) struct Strip {
    pub(super) slot: Slot,
    pub(super) first_row: u32,
    pub(super) rows: u32,
    pub(super) bytes: Vec<u8>,
}

enum Message {
    Strip(Strip),
    /// Sent after the last strip, or in place of what could not be read.
    Finished(Result<(), ReadError>),
}

/// Why the pictures could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ReadError {
    Unreadable {
        file: &'static str,
        reason: String,
    },
    Length {
        file: &'static str,
        found: u64,
        expected: u64,
    },
    Sum {
        file: &'static str,
    },
    NoThread(String),
    /// The reading thread ended without saying how it went.
    Broke,
}

impl fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { file, reason } => {
                write!(formatter, "{file} cannot be read: {reason}")
            }
            Self::Length {
                file,
                found,
                expected,
            } => write!(formatter, "{file} has {found} bytes, not {expected}"),
            Self::Sum { file } => write!(formatter, "{file} differs from its sum in the index"),
            Self::NoThread(reason) => {
                write!(
                    formatter,
                    "no thread to read the pictures on could start: {reason}"
                )
            }
            Self::Broke => formatter.write_str("the reading of the pictures broke off"),
        }
    }
}

impl std::error::Error for ReadError {}

/// The four pictures on their way from the disk to the card.
pub(super) struct Delivery {
    /// The pictures to be written, in the order of [`Slot::ALL`].
    pictures: [AssetId<Image>; 4],
    messages: Mutex<Receiver<Message>>,
    outcome: OnceLock<Result<(), ReadError>>,
}

impl Delivery {
    /// Starts reading `files` of `folder` in strips of about `strip_bytes`.
    pub(super) fn start(
        folder: PathBuf,
        files: [PictureFile; 4],
        strip_bytes: usize,
        pictures: [AssetId<Image>; 4],
    ) -> Result<Self, ReadError> {
        let (sender, messages) = sync_channel(STRIPS_IN_THE_CHANNEL);
        thread::Builder::new()
            .name("sun-record".to_owned())
            .spawn(move || read_all(&folder, &files, strip_bytes, &sender))
            .map_err(|error| ReadError::NoThread(error.to_string()))?;
        Ok(Self {
            pictures,
            messages: Mutex::new(messages),
            outcome: OnceLock::new(),
        })
    }

    pub(super) fn pictures(&self) -> [AssetId<Image>; 4] {
        self.pictures
    }

    /// Hands the next strip to `write`, if one is waiting.
    pub(super) fn hand_on(&self, write: impl FnOnce(&Strip)) {
        let messages = self.messages.lock().unwrap_or_else(PoisonError::into_inner);
        let outcome = match messages.try_recv() {
            Ok(Message::Strip(strip)) => return write(&strip),
            Ok(Message::Finished(outcome)) => outcome,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(ReadError::Broke),
        };
        // The first answer stays: after it the reader is gone, which is no news.
        let _ = self.outcome.set(outcome);
    }

    /// How the reading ended, once every strip before its end has been handed on.
    pub(super) fn outcome(&self) -> Option<&Result<(), ReadError>> {
        self.outcome.get()
    }
}

fn read_all(
    folder: &Path,
    files: &[PictureFile],
    strip_bytes: usize,
    messages: &SyncSender<Message>,
) {
    let outcome = files.iter().try_for_each(|file| {
        let read = read_picture(folder, file, strip_bytes, |strip| {
            match messages.send(Message::Strip(strip)) {
                Ok(()) => ControlFlow::Continue(()),
                Err(_) => ControlFlow::Break(()),
            }
        });
        match read {
            Ok(ControlFlow::Continue(())) => Ok(()),
            Ok(ControlFlow::Break(())) => Err(None),
            Err(error) => Err(Some(error)),
        }
    });
    let outcome = match outcome {
        Ok(()) => Ok(()),
        Err(Some(error)) => Err(error),
        // Nobody takes the strips any more.
        Err(None) => return,
    };
    // Nobody may be left to hear it, and then it is of no use.
    let _ = messages.send(Message::Finished(outcome));
}

/// Reads one picture and hands its strips to `hand` until that breaks off. The sum of the whole
/// file is known only after its last strip.
fn read_picture(
    folder: &Path,
    file: &PictureFile,
    strip_bytes: usize,
    mut hand: impl FnMut(Strip) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, ReadError> {
    let name = file.slot.file_name();
    let unreadable = |error: io::Error| ReadError::Unreadable {
        file: name,
        reason: error.to_string(),
    };
    let mut reader = File::open(folder.join(name)).map_err(unreadable)?;
    let (found, expected) = (reader.metadata().map_err(unreadable)?.len(), file.bytes());
    if found != expected {
        return Err(ReadError::Length {
            file: name,
            found,
            expected,
        });
    }
    let mut sum = Sha256::new();
    let rows_at_once = file.rows_in_a_strip(strip_bytes);
    let mut first_row = 0;
    while first_row < file.side {
        let rows = rows_at_once.min(file.side - first_row);
        let mut bytes = vec![0; rows as usize * file.row_bytes()];
        reader.read_exact(&mut bytes).map_err(unreadable)?;
        sum.update(&bytes);
        let strip = Strip {
            slot: file.slot,
            first_row,
            rows,
            bytes,
        };
        if hand(strip).is_break() {
            return Ok(ControlFlow::Break(()));
        }
        first_row += rows;
    }
    if format!("{:x}", sum.finalize()) == file.sha256 {
        Ok(ControlFlow::Continue(()))
    } else {
        Err(ReadError::Sum { file: name })
    }
}
