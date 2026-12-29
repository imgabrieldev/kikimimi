/// Whether somebody is at the computer.
pub trait IdleTime: Send + Sync {
    /// For how many milliseconds nobody pressed a key nor moved the pointer. `None` where the system does not tell.
    fn untouched(&self) -> Option<i64>;
}
