use chrono::{DateTime, Utc};
use rand::{rngs::ThreadRng, seq::IndexedRandom};

pub trait DateSelector {
    fn choose(&mut self, options: &[DateTime<Utc>]) -> Option<DateTime<Utc>>;
}

#[derive(Default)]
pub struct RandomSelector {
    rng: ThreadRng,
}

impl DateSelector for RandomSelector {
    fn choose(&mut self, options: &[DateTime<Utc>]) -> Option<DateTime<Utc>> {
        options.choose(&mut self.rng).copied()
    }
}
