//! Threads that resample pictures.
use exact_canonical::{Picture, RasterKey};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, mpsc},
};

const THREADS: usize = 4;

/// The decoded pictures of a view, and the threads that resample them for its page.
pub struct Workers {
    pictures: HashMap<u32, Arc<Picture>>,
    ask: mpsc::Sender<(RasterKey, Arc<Picture>)>,
    done: mpsc::Receiver<(RasterKey, Vec<u8>)>,
    asked: HashSet<RasterKey>,
}

impl Workers {
    pub fn start() -> Self {
        let (ask, asks) = mpsc::channel::<(RasterKey, Arc<Picture>)>();
        let (give, done) = mpsc::channel();
        let asks = Arc::new(Mutex::new(asks));
        for _ in 0..THREADS {
            let (asks, give) = (asks.clone(), give.clone());
            // A thread ends with the view, which holds the other ends of its channels.
            std::thread::spawn(move || {
                loop {
                    let asked = asks.lock().unwrap().recv();
                    let Ok((key, picture)) = asked else { return };
                    if give.send((key, key.resample(&picture))).is_err() {
                        return;
                    }
                }
            });
        }
        Self {
            pictures: HashMap::new(),
            ask,
            done,
            asked: HashSet::new(),
        }
    }

    pub fn insert(&mut self, number: u32, picture: Picture) {
        self.pictures.insert(number, Arc::new(picture));
    }

    pub fn ask(&mut self, wanted: Vec<RasterKey>) {
        for key in wanted {
            if let Some(picture) = self.pictures.get(&key.picture)
                && self.asked.insert(key)
            {
                self.ask.send((key, picture.clone())).unwrap();
            }
        }
    }

    /// Gives what is done since the last call.
    pub fn give(&mut self, mut to: impl FnMut(RasterKey, Vec<u8>)) {
        for (key, pixels) in self.done.try_iter() {
            self.asked.remove(&key);
            to(key, pixels);
        }
    }
}
