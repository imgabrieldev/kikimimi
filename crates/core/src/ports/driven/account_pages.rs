use std::fmt;

use crate::domain::account::AccountId;
use crate::domain::pages::Place;

/// Why a page could not be opened, or what it left could not be erased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageError(pub String);

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for PageError {}

/// The pages of the accounts, wherever they are. Each account has a session that no other one's page sees. This is what is
/// asked of them; what they say arrives at the desk, with the page it came from.
pub trait AccountPages: Send + Sync {
    /// Opens the account's page at this place, out of sight. A page that is there already goes there.
    fn open(&self, id: AccountId, place: &Place) -> Result<(), PageError>;
    /// Takes the page away. The session stays.
    fn close(&self, id: AccountId);
    /// Puts this account's page in the call's tab, and any other one out of sight.
    fn show(&self, id: Option<AccountId>);
    /// Shows the service's sign-in for this account, in a window of its own, or brings that window to the front.
    fn sign_in(&self, id: AccountId) -> Result<(), PageError>;
    fn end_sign_in(&self, id: AccountId);
    /// Ends the session at the service and erases what it left here. It takes a few seconds, and is waited for.
    fn forget(&self, id: AccountId) -> Result<(), PageError>;
}
