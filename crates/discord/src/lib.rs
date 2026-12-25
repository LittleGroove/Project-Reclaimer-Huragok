// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Huragok's Discord bot: one Discord, one bot (D6), both halves of it: its core and moderation, then the stats and
//! the extras. Built on twilight (the gateway, the web client, Discord's types), with every request through one outbox
//! that keeps Discord's pace and its refusal guard (X7, D5, D6: twilight's own rate limiter is off).
//!
//! ```text
//!   service ──► Bot (the fleet's thread, the database) ──► Effect::Http ──► runner::Http (twilight-http) ──┐
//!      ▲            ▲   decisions only, no I/O              Effect::Connect ──► runner::Gateway (twilight) ─┤
//!      │            └──────────── Input::Http, Input::Dispatch, Input::Closed ◄───────────────────────────┘
//!      └── Effect::Vergil (a command as a member), Effect::Tell (a line in game), Effect::Log
//! ```
//!
//! - [`bot`]: the bot, its inputs and effects, signing in (logins counted, the portal's switches read first).
//! - [`outbox`]: every request's pace, its priority, its retries, and what's never retried.
//! - [`rest`]: a request, and what came of it as Discord's answers are judged.
//! - [`settings`]: the `discord` settings and the message kinds, over the defaults; [`texts`]: the words.
//! - [`facts`]: what Discord says is true, kept from the gateway.
//! - [`card`], [`tickets`], [`feeds`]: one incident, one card; what happened, posted where it should be.
//! - [`interactions`], [`moderation`], [`people`], [`links`], [`panels`]: slash commands, a ticket's buttons,
//!   reports, appeals and Contact staff, linking, the setup panels (D3).
//! - [`ranks`], [`rolesync`]: who someone in Discord is to Huragok, and the roles that say so.
//! - [`status`]: the board, the presence line, kept posts, tidying, the check and the test.
//! - [`serverfeed`]: the per-server feed channel (D4); [`rule_posts`]: an event rule's post (E9); [`rules_editor`]: the
//!   event rules' editor in `/huragok setup`, for faculty (E9 stage 6, P20).
//! - [`host`]: the host's own edits from the window and the terminal; [`power`]: `/server`'s power panel.
//! - The second half: [`standings`] (`/stats`, `/leaderboard`, the boards, Red against Blue, each game's Carnage
//!   Report and its kill feed, seasons' posts), [`sides`] (Sides and its roles), [`films`] (a game's theater film),
//!   [`extras`] (the bot's bio and nickname, channel names and topics, voice-channel status, seeding pings,
//!   `/notify`).
//! - [`model`]: what comes in from Discord; [`clean`]: players' and servers' text as it may be posted; [`store`]: the
//!   bot's rows.
//! - [`runner`]: the gateway and the web client, on the service's runtime.
//! - `fake` (feature `fake`): a fake Discord, its web API and its gateway, for the tests.

#![warn(missing_docs)]

pub mod bot;
pub mod card;
pub mod clean;
pub mod facts;
pub mod extras;
pub mod feeds;
pub mod films;
pub mod host;
pub mod interactions;
pub mod links;
pub mod model;
pub mod moderation;
pub mod outbox;
pub mod panels;
pub mod people;
pub mod power;
pub mod ranks;
pub mod rest;
pub mod rolesync;
pub mod rule_posts;
pub mod rules_editor;
pub mod runner;
pub mod serverfeed;
pub mod settings;
pub mod sides;
pub mod standings;
pub mod status;
pub mod store;
pub mod texts;
pub mod tickets;

#[cfg(feature = "fake")]
pub mod fake;

pub use bot::{Bot, Clock, Cx, Effect, Happened, Input, Level, OnNow, Phase, ServerNow, Token, View, ViewChannel};
pub use rest::{Call, File, Method, Outcome};
pub use settings::Settings;
