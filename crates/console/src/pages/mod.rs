//! The pages: each draws its list from what the service sent, opens what's picked under it, and takes its own keys
//! (listed once here, for the help line and the `?` page alike).

pub mod alerts;
pub mod discord;
pub mod huragok;
pub mod log;
pub mod moderation;
pub mod players;
pub mod rules;
pub mod servers;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use service::ipc::Request;

use crate::form::{Form, Then};
use crate::link::Connection;
use crate::{Console, Page};

/// A page's own keys: (the key, a word for the help line, what it does).
pub type Keys = &'static [(&'static str, &'static str, &'static str)];

/// The keys a page takes beside every page's.
pub fn keys(page: Page) -> Keys {
    match page {
        Page::Servers => servers::KEYS,
        Page::Players => players::KEYS,
        Page::Moderation => moderation::KEYS,
        Page::Rules => rules::KEYS,
        Page::Discord => discord::KEYS,
        Page::Huragok => huragok::KEYS,
        Page::Log => log::KEYS,
        Page::Alerts => alerts::KEYS,
    }
}

/// A key for the page shown: whether it took it.
pub(crate) fn key(console: &mut Console, key: KeyEvent) -> bool {
    let down = matches!(console.model.connection, Connection::NotRunning | Connection::Lost(_));
    if down && key.code == KeyCode::Char('s') && !matches!(console.page, Page::Log | Page::Alerts) {
        console.start_service();
        return true;
    }
    match console.page {
        Page::Servers => servers::key(console, key),
        Page::Players => players::key(console, key),
        Page::Moderation => moderation::key(console, key),
        Page::Rules => rules::key(console, key),
        Page::Discord => discord::key(console, key),
        Page::Huragok => huragok::key(console, key),
        Page::Log => log::key(console, key),
        Page::Alerts => alerts::key(console, key),
    }
}

/// The page shown, in `area`.
pub(crate) fn draw(console: &mut Console, frame: &mut Frame, area: Rect) {
    match console.page {
        Page::Servers => servers::draw(console, frame, area),
        Page::Players => players::draw(console, frame, area),
        Page::Moderation => moderation::draw(console, frame, area),
        Page::Rules => rules::draw(console, frame, area),
        Page::Discord => discord::draw(console, frame, area),
        Page::Huragok => huragok::draw(console, frame, area),
        Page::Log => log::draw(console, frame, area),
        Page::Alerts => alerts::draw(console, frame, area),
    }
}

/// A form sent: the request it makes and where its answer shows (none: nothing to send, and the form may stay open).
pub(crate) fn sent(console: &mut Console, form: &Form) -> Option<(Request, String)> {
    match &form.then {
        Then::Server(..) | Then::Say(..) => servers::sent(console, form),
        Then::Moderate(..) | Then::ClearStrikes(..) | Then::Find => players::sent(console, form),
        Then::BanName => moderation::sent(console, form),
        Then::Setting(..) => huragok::sent(console, form),
        Then::Filter => log::sent(console, form),
    }
}

/// How many lines a page's list shows at once in `area` (for Page Up and Page Down).
pub(crate) fn page_lines(console: &Console) -> usize {
    console.body_height.saturating_sub(4).max(1)
}
