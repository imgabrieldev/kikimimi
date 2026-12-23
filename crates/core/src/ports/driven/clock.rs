use crate::domain::EpochMs;

pub trait Clock: Send + Sync {
    fn now(&self) -> EpochMs;
}
