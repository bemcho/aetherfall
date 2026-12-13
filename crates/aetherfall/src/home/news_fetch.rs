//! The digest's one background fetch: its own thread, its stop switch and the result it sends
//! back, so the panel and the home clock never wait on a network (M22 Task 8, NEWS 6).

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
};

use af_news::cache::Cache;
use af_news::{NewsConfig, SourceSet};
use bevy::prelude::*;

use super::news::{self, FetchOutcome};

/// The one background fetch: the result channel of the run in flight, and the stop switch a
/// source-set change, the switch going off or a quit raises before the next request (NEWS 6).
#[derive(Resource)]
pub struct NewsFetch {
    rx: Mutex<Option<Receiver<FetchEnd>>>,
    stop: Arc<AtomicBool>,
}

impl Default for NewsFetch {
    fn default() -> Self {
        Self {
            rx: Mutex::new(None),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// How a finished run ended: its outcome, the cache-write error that stopped it, or a thread
/// that died without a result (NEWS 6).
pub enum FetchEnd {
    Done(FetchOutcome),
    Failed(String),
    Lost,
}

impl NewsFetch {
    /// Whether a run is still going: no second one starts, and a requested replacement waits for
    /// this one's result so the persisted attempts stay visible (NEWS 6).
    pub fn in_flight(&self) -> bool {
        self.lock().is_some()
    }

    /// Starts the run on a thread of its own, with the request function reachable only from that
    /// thread: no main-thread network, no waiting (NEWS 6, Review Focus 3).
    pub fn start(&mut self, config: NewsConfig, set: SourceSet, cache: Cache, cache_path: &Path) {
        self.stop.store(false, Ordering::Relaxed);
        let (tx, rx) = channel();
        *self.lock() = Some(rx);
        let cache_path = cache_path.to_path_buf();
        let stop = self.stop.clone();
        std::thread::spawn(move || {
            let agent = news::http_agent(&config.fetch);
            let outcome = news::refresh(
                &config,
                set,
                cache,
                news::now_s,
                std::thread::sleep,
                || !stop.load(Ordering::Relaxed),
                |feed| news::http_get(&agent, &feed.url, &config.fetch),
                |cache| af_news::cache::write(&cache_path, cache),
            );
            let end = match outcome {
                Ok(outcome) => FetchEnd::Done(outcome),
                Err(error) => FetchEnd::Failed(error),
            };
            let _ = tx.send(end);
        });
    }

    /// Asks the run to stop before its next request; the worker still reads its result and writes
    /// the cache, so its attempt stamps stay visible (NEWS 6).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether a stop is asked for, which an app test reads instead of watching a thread (NEWS 6).
    #[cfg(test)]
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The finished run's result, or `None` while it is still going.
    pub fn take(&self) -> Option<FetchEnd> {
        let rx = self.lock();
        let rx = rx.as_ref()?;
        match rx.try_recv() {
            Ok(end) => Some(end),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(FetchEnd::Lost),
        }
    }

    /// Forgets the finished run, so a requested replacement may start (NEWS 6).
    pub fn finish(&mut self) {
        *self.lock() = None;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Receiver<FetchEnd>>> {
        self.rx.lock().expect("the news fetch's lock")
    }
}

/// How many fetches the app decided to run: the game starts the thread, and an app test reads
/// this count, because a test app starts none (NEWS 6).
#[derive(Resource, Default)]
pub struct FetchRequests(pub usize);

impl FetchRequests {
    /// Records one fetch the app decided to run (NEWS 6).
    pub fn ask(&mut self) {
        self.0 += 1;
    }
}
