/// The call, wherever Meet runs. This is what the app asks of it; what it tells arrives as
/// [`FeedEvent`](crate::domain::feed::FeedEvent)s and pieces of media.
pub trait MeetingFeed: Send + Sync {
    /// Records every track and says everything it sees again, since what came before was not kept.
    fn begin(&self);
    /// Hands over what is left and ends every track.
    fn end(&self);
    /// A track went silent. If its pictures or sound still arrive, its recorder died and another one starts,
    /// under the next name.
    fn check(&self, track: &str);
}
