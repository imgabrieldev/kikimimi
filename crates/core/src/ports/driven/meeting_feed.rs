/// The call, wherever Meet runs. This is what the app asks of it; what it tells arrives as
/// [`FeedEvent`](crate::domain::feed::FeedEvent)s and pieces of media.
pub trait MeetingFeed: Send + Sync {
    /// Records every track and says everything it sees again, since what came before was not kept.
    fn begin(&self);
    /// Hands over what is left and ends every track.
    fn end(&self);
    /// Starts another recorder for a track that went silent.
    fn restart(&self, track: &str);
}
