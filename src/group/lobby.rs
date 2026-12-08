//! Looking before joining: the connection Home keeps while it is on screen,
//! to show how many riders are on which roads. It says Hello and asks for
//! the room counts (ListRooms); it never joins a room, so nobody sees the
//! rider and nothing about the ride leaves the computer. It exists only
//! while Home is showing and riding with others is on.

use super::me::Me;
use super::net::{Event, Handle, Params, Phase, RoomAsk, ServerUrl, Wake};
use super::Status;
use crate::store::Settings;
use relay_wire::{RoomCount, RoomInfo};
use std::path::Path;

/// What the server said to a friend's code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Info(RoomInfo),
    /// The server turned the question down (a `reject` code).
    Refused(u8),
}

#[derive(Default)]
pub struct Lobby {
    handle: Option<Handle>,
    url: Option<String>,
    phase: Option<Phase>,
    connected: bool,
    counts: Option<Vec<RoomCount>>,
    reply: Option<Reply>,
    operator: String,
    /// Network threads started: none while nobody is looking at Home.
    pub threads_started: u32,
}

impl Lobby {
    /// Connect to `want` (Home is showing and riding with others is on), or let go
    /// (`None`). Called every frame; it does work only when that changes.
    pub fn sync(
        &mut self,
        want: Option<&ServerUrl>,
        settings: &Settings,
        data_dir: &Path,
        wake: impl FnOnce() -> Wake,
    ) {
        let Some(url) = want else {
            self.stop();
            return;
        };
        if self.url.as_deref() == Some(url.text.as_str()) {
            return;
        }
        self.stop();
        let params = Params {
            url: url.clone(),
            me: Me::load(data_dir, settings),
            place: None,
            ask: RoomAsk::Open,
        };
        self.url = Some(url.text.clone());
        match Handle::spawn(params, wake()) {
            Ok(h) => {
                self.threads_started += 1;
                self.handle = Some(h);
                self.phase = Some(Phase::Connecting);
            }
            Err(_) => self.phase = Some(Phase::Unreachable),
        }
    }

    /// Say goodbye and forget what was counted.
    pub fn stop(&mut self) {
        self.handle = None;
        self.url = None;
        self.phase = None;
        self.connected = false;
        self.counts = None;
        self.reply = None;
    }

    pub fn close(&mut self) {
        if let Some(h) = self.handle.take() {
            h.close();
        }
        self.stop();
    }

    pub fn active(&self) -> bool {
        self.handle.is_some()
    }

    /// Take in what has arrived.
    pub fn pump(&mut self) {
        let Some(h) = &self.handle else { return };
        let events: Vec<Event> = h.events.try_iter().collect();
        for ev in events {
            match ev {
                Event::Link { phase, .. } => {
                    self.connected = false;
                    self.phase = Some(phase);
                    // Counts from before the connection broke are not shown.
                    self.counts = None;
                }
                Event::Welcome { operator, .. } => {
                    self.connected = true;
                    self.operator = operator;
                }
                Event::Counts(c) => self.counts = Some(c),
                Event::Room(info) => self.reply = Some(Reply::Info(info)),
                Event::Rejected(code) => self.reply = Some(Reply::Refused(code)),
                _ => {}
            }
        }
    }

    /// Ask which road a friend's code (plain form) is on. The answer comes
    /// through `reply`; it is sent as soon as the connection is up.
    pub fn lookup(&mut self, code: &str) {
        self.reply = None;
        if let Some(h) = &self.handle {
            h.lookup(code);
        }
    }

    /// The answer to the last `lookup`, once it has come (taken: it is
    /// given once).
    pub fn take_reply(&mut self) -> Option<Reply> {
        self.reply.take()
    }

    /// The counts, only while the connection that made them is up.
    pub fn counts(&self) -> Option<&[RoomCount]> {
        if self.connected {
            self.counts.as_deref()
        } else {
            None
        }
    }

    /// What the connection is doing, in the words the ride uses. `None`
    /// when nothing is connected or being tried (not looking).
    pub fn status(&self) -> Status {
        if self.handle.is_none() && self.phase.is_none() {
            return Status::Off;
        }
        if self.connected {
            return Status::Connected { others: 0 };
        }
        match self.phase {
            None | Some(Phase::Connecting) => Status::Connecting,
            Some(Phase::Reconnecting) => Status::Reconnecting,
            Some(Phase::Unreachable) => Status::Unreachable,
            Some(Phase::Refused(c)) => Status::Refused(c),
        }
    }

    pub fn operator(&self) -> &str {
        &self.operator
    }
}
