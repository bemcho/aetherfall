//! The frames' way to disk: a few threads behind a bounded queue. A full queue
//! makes the game wait, so no frame is dropped, and the first failure stops the
//! writing and is kept with the last frame before which nothing is missing.

use std::{
    collections::BTreeSet,
    fmt,
    fs::{self, File},
    io::{self, BufWriter, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
};

use bevy::math::UVec2;

/// One picture of the film, 8-bit RGB, rows from the top.
pub(crate) struct Frame {
    pub(crate) number: u32,
    pub(crate) size: UVec2,
    pub(crate) rgb: Vec<u8>,
}

/// Where the frames go. It is called from several threads.
pub(super) trait FrameSink: Send + Sync + 'static {
    fn write(&self, frame: &Frame) -> Result<(), WriteError>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum WriteError {
    File { path: PathBuf, reason: String },
    WriterDied,
}

impl fmt::Display for WriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { path, reason } => write!(formatter, "{}: {reason}", path.display()),
            Self::WriterDied => formatter.write_str("a frame writer thread died"),
        }
    }
}

impl std::error::Error for WriteError {}

pub(super) fn frame_name(number: u32) -> String {
    format!("frame_{number:06}.png")
}

/// PNG files in a folder. A frame has its name only once it is whole.
pub(super) struct PngFolder(pub(super) PathBuf);

impl FrameSink for PngFolder {
    fn write(&self, frame: &Frame) -> Result<(), WriteError> {
        write_whole(&self.0.join(frame_name(frame.number)), |file| {
            encode(frame, file)
        })
    }
}

/// Writes a file under a `.tmp` name and renames it, so that it is never seen
/// half written.
pub(crate) fn write_whole(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> Result<(), WriteError> {
    let mut part = path.as_os_str().to_owned();
    part.push(".tmp");
    let part = PathBuf::from(part);
    let written = File::create(&part)
        .and_then(|file| {
            let mut file = BufWriter::new(file);
            write(&mut file)?;
            file.flush()
        })
        .and_then(|()| fs::rename(&part, path));
    written.map_err(|error| {
        // The write's own error says more than a second one from the clean-up.
        let _ = fs::remove_file(&part);
        WriteError::File {
            path: path.to_owned(),
            reason: error.to_string(),
        }
    })
}

pub(crate) fn encode(frame: &Frame, file: &mut BufWriter<File>) -> io::Result<()> {
    let mut encoder = png::Encoder::new(file, frame.size.x, frame.size.y);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&frame.rgb)?;
    Ok(writer.finish()?)
}

/// What the threads have done so far.
#[derive(Default)]
struct Progress {
    /// Frames 0 up to this one, not included, are all on disk.
    whole_up_to: u32,
    /// Frames on disk after the first one that is not.
    ahead: BTreeSet<u32>,
    /// The lowest frame that could not be written, and why.
    failed: Option<(u32, WriteError)>,
}

impl Progress {
    /// A frame before the failed one still counts, so that the last good frame is the true one.
    fn wants(&self, number: u32) -> bool {
        self.failed
            .as_ref()
            .is_none_or(|(failed, _)| number < *failed)
    }

    fn failure(&self) -> Option<WriteError> {
        self.failed.as_ref().map(|(_, error)| error.clone())
    }

    fn note(&mut self, number: u32, written: Result<(), WriteError>) {
        match written {
            Ok(()) => {
                self.ahead.insert(number);
                while self.ahead.remove(&self.whole_up_to) {
                    self.whole_up_to += 1;
                }
            }
            Err(error) => {
                if self.wants(number) {
                    self.failed = Some((number, error));
                }
            }
        }
    }
}

/// How the writing ended.
#[derive(Debug, PartialEq)]
pub(super) struct Written {
    /// Frames from 0 on with none missing.
    pub(super) frames: u32,
    pub(super) failure: Option<WriteError>,
}

pub(super) struct Writer {
    queue: SyncSender<Frame>,
    threads: Vec<JoinHandle<()>>,
    progress: Arc<Mutex<Progress>>,
}

impl Writer {
    pub(super) fn start(
        sink: impl FrameSink,
        threads: NonZeroUsize,
        queued: usize,
    ) -> io::Result<Self> {
        let (queue, frames) = sync_channel(queued);
        let frames = Arc::new(Mutex::new(frames));
        let sink = Arc::new(sink);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let threads = (0..threads.get())
            .map(|number| {
                let (frames, sink) = (frames.clone(), sink.clone());
                let progress = progress.clone();
                thread::Builder::new()
                    .name(format!("frame-writer-{number}"))
                    .spawn(move || write_frames(&frames, sink.as_ref(), &progress))
            })
            .collect::<io::Result<_>>()?;
        Ok(Self {
            queue,
            threads,
            progress,
        })
    }

    /// Hands a frame over, waiting while the queue is full. After a failure no
    /// frame is taken.
    pub(super) fn submit(&self, frame: Frame) -> Result<(), WriteError> {
        if let Some(failure) = self.failure() {
            return Err(failure);
        }
        self.queue.send(frame).map_err(|_| WriteError::WriterDied)
    }

    pub(super) fn failure(&self) -> Option<WriteError> {
        locked(&self.progress).failure()
    }

    /// Waits for every queued frame.
    pub(super) fn finish(self) -> Written {
        drop(self.queue);
        let mut died = false;
        for thread in self.threads {
            died |= thread.join().is_err();
        }
        let progress = locked(&self.progress);
        Written {
            frames: progress.whole_up_to,
            failure: progress
                .failure()
                .or(died.then_some(WriteError::WriterDied)),
        }
    }
}

/// A panic elsewhere leaves the numbers as true as they were.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write_frames(frames: &Mutex<Receiver<Frame>>, sink: &dyn FrameSink, progress: &Mutex<Progress>) {
    loop {
        // The queue is free for the other threads while this one writes.
        let next = locked(frames).recv();
        let Ok(frame) = next else {
            return;
        };
        // After a failure the queue is emptied, so that the game is never left waiting.
        if !locked(progress).wants(frame.number) {
            continue;
        }
        let written = sink.write(&frame);
        locked(progress).note(frame.number, written);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::{
        sync::mpsc::{Sender, channel},
        time::Duration,
    };

    use super::*;
    use crate::tests::Scratch;

    pub(in crate::capture) fn frame(number: u32) -> Frame {
        Frame {
            number,
            size: UVec2::new(2, 1),
            rgb: vec![10, 20, 30, 40, 50, 60],
        }
    }

    /// Keeps the numbers it is given and fails on one of them.
    pub(in crate::capture) struct FakeSink {
        pub(in crate::capture) written: Sender<u32>,
        pub(in crate::capture) fails_at: Option<u32>,
    }

    impl FrameSink for FakeSink {
        fn write(&self, frame: &Frame) -> Result<(), WriteError> {
            if self.fails_at == Some(frame.number) {
                return Err(WriteError::File {
                    path: frame_name(frame.number).into(),
                    reason: "the disk is full".to_owned(),
                });
            }
            self.written.send(frame.number).expect("a listening test");
            Ok(())
        }
    }

    fn one_thread(sink: impl FrameSink, queued: usize) -> Writer {
        Writer::start(sink, NonZeroUsize::MIN, queued).unwrap()
    }

    #[test]
    fn a_failing_sink_stops_the_writing_and_names_the_last_good_frame() {
        let (written, seen) = channel();
        let writer = one_thread(
            FakeSink {
                written,
                fails_at: Some(2),
            },
            8,
        );
        for number in 0..5 {
            // The failure may or may not be known yet; either way nothing more is written.
            let _ = writer.submit(frame(number));
        }
        let ended = writer.finish();
        assert_eq!(ended.frames, 2);
        assert!(matches!(ended.failure, Some(WriteError::File { .. })));
        assert_eq!(seen.try_iter().collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn a_frame_written_out_of_order_counts_once_the_gap_is_filled() {
        let mut progress = Progress::default();
        progress.note(1, Ok(()));
        assert_eq!(progress.whole_up_to, 0);
        progress.note(0, Ok(()));
        assert_eq!(progress.whole_up_to, 2);
    }

    #[test]
    fn a_frame_before_the_failed_one_is_still_wanted() {
        let full = |number: u32| WriteError::File {
            path: frame_name(number).into(),
            reason: "the disk is full".to_owned(),
        };
        let mut progress = Progress::default();
        progress.note(3, Err(full(3)));
        progress.note(1, Err(full(1)));
        progress.note(2, Err(full(2)));

        assert_eq!(progress.failure(), Some(full(1)));
        assert!(progress.wants(0));
        assert!(!progress.wants(2));
    }

    /// Writes nothing until the test lets it.
    struct HeldSink(Mutex<Receiver<()>>);

    impl FrameSink for HeldSink {
        fn write(&self, _: &Frame) -> Result<(), WriteError> {
            let _ = locked(&self.0).recv();
            Ok(())
        }
    }

    #[test]
    fn a_full_queue_makes_the_game_wait_and_drops_no_frame() {
        let (release, held) = channel();
        let writer = one_thread(HeldSink(Mutex::new(held)), 1);
        let (submitted, third) = channel();
        let waiting = thread::spawn(move || {
            // One frame is with the thread and one is queued before the third.
            for number in 0..3 {
                writer.submit(frame(number)).unwrap();
            }
            submitted.send(()).unwrap();
            writer.finish()
        });
        assert!(third.recv_timeout(Duration::from_millis(200)).is_err());
        drop(release);
        third.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(
            waiting.join().unwrap(),
            Written {
                frames: 3,
                failure: None
            }
        );
    }

    #[test]
    fn a_frame_is_an_8_bit_rgb_png_under_its_number() {
        let scratch = Scratch::new("capture-png");
        PngFolder(scratch.0.clone()).write(&frame(7)).unwrap();
        let file = File::open(scratch.0.join("frame_000007.png")).unwrap();
        let mut reader = png::Decoder::new(io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(info.color_type, png::ColorType::Rgb);
        assert_eq!(info.bit_depth, png::BitDepth::Eight);
        assert_eq!(pixels, frame(7).rgb);
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1, "no .tmp left");
    }

    #[test]
    fn a_frame_that_cannot_be_written_leaves_nothing_behind() {
        let scratch = Scratch::new("capture-png-refused");
        fs::create_dir(scratch.0.join("frame_000000.png")).unwrap();
        let error = PngFolder(scratch.0.clone()).write(&frame(0)).unwrap_err();
        assert!(error.to_string().contains("frame_000000.png"), "{error}");
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1, "no .tmp left");
    }
}
