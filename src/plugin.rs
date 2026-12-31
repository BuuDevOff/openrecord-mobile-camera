//! The conversation with OpenRecord: the settings, the pictures it asks for,
//! and the sound.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_plugin_kit::sdk::{Draw, Event, PluginSession, SdkError};

use crate::card::{self, Card};
use crate::identity;
use crate::network::{self, Place};
use crate::phone::{Now, Phone, Shown};
use crate::server::Server;
use crate::settings::{self, Away, Settings};
use crate::sound;

/// The same as in `plugin.json`: OpenRecord checks.
pub const ID: &str = "studio.openrecord.mobile-camera";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The addresses of the computer are read again this often, in heartbeats of
/// about a second.
const LOOK_EVERY: u64 = 5;

/// What a source shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum View {
    Card(Card),
    /// The picture of this number.
    Camera(u64),
    Nothing,
}

/// One source, or several with the same settings.
struct Source {
    picture: u32,
    settings: Settings,
    /// What was drawn last: nothing is drawn again until it changes.
    drawn: Option<View>,
}

/// The door the phone comes through.
enum Door {
    Closed,
    Open(Server),
    /// It could not be opened, and will be tried again.
    Failed(Card),
}

struct Plugin {
    folder: PathBuf,
    phone: Arc<Phone>,
    door: Door,
    /// The local addresses of this computer.
    places: Vec<Place>,
    /// The sources shown, the one set last at the end: the phone follows it.
    sources: Vec<Source>,
}

/// Answer OpenRecord until it stops the plugin. `folder` is the plugin's own.
pub fn run<R: Read, W: Write>(input: R, output: W, folder: &Path) -> Result<(), SdkError> {
    let mut session = PluginSession::connect(input, output, ID, VERSION)?;
    let mut plugin = Plugin {
        folder: folder.to_owned(),
        phone: Arc::new(Phone::new()),
        door: Door::Closed,
        places: network::places(),
        sources: Vec::new(),
    };
    session.offer_settings(settings::offered(&plugin.places))?;
    loop {
        match session.next_event() {
            Ok(Event::Tick(number)) if number.is_multiple_of(LOOK_EVERY) => {
                let places = network::places();
                if places != plugin.places {
                    plugin.places = places;
                    session.offer_settings(settings::offered(&plugin.places))?;
                }
                plugin.see_to_door();
            }
            Ok(Event::PictureSettings { picture, settings }) => {
                plugin.set(picture, Settings::read(&settings));
            }
            Ok(Event::PictureEnd(picture)) => plugin.end(picture),
            Ok(Event::Draw(asked)) => plugin.draw(&mut session, asked)?,
            Ok(Event::MakeSound(wanted)) => {
                let samples = plugin.phone.sound(wanted.ms).unwrap_or_default();
                session.sound(wanted, sound::RATE, 1, &samples)?;
            }
            Ok(Event::Shutdown | Event::Closed) | Err(SdkError::Shutdown) => return Ok(()),
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
}

impl Plugin {
    /// The address the phone is to use now.
    fn address(&self) -> Option<Ipv4Addr> {
        let chosen = self.sources.last()?.settings.address;
        let there = |address: &Ipv4Addr| {
            address.is_loopback() || self.places.iter().any(|place| place.address == *address)
        };
        match chosen {
            Some(address) => Some(address).filter(there),
            None => self.places.first().map(|place| place.address),
        }
    }

    /// Open the door while a source is shown, at the right address, and close
    /// it otherwise.
    fn see_to_door(&mut self) {
        if self.sources.is_empty() {
            if !matches!(self.door, Door::Closed) {
                self.door = Door::Closed;
                self.phone.rest();
            }
            return;
        }
        let Some(address) = self.address() else {
            self.door = Door::Failed(Card::NoNetwork);
            return;
        };
        if matches!(&self.door, Door::Open(server) if server.address().ip() == address) {
            return;
        }
        // The old one first: the new one may want its port.
        self.door = Door::Closed;
        let opened = identity::tls(&self.folder, address)
            .map_err(std::io::Error::other)
            .and_then(|tls| Server::open(address, tls, Arc::clone(&self.phone)));
        self.door = match opened {
            Ok(server) => Door::Open(server),
            Err(_) => Door::Failed(Card::NoPort),
        };
    }

    fn set(&mut self, picture: u32, settings: Settings) {
        self.sources.retain(|source| source.picture != picture);
        self.phone.ask(&settings.wanted);
        self.sources.push(Source {
            picture,
            settings,
            drawn: None,
        });
        self.see_to_door();
    }

    fn end(&mut self, picture: u32) {
        self.sources.retain(|source| source.picture != picture);
        if let Some(source) = self.sources.last() {
            self.phone.ask(&source.settings.wanted);
        }
        self.see_to_door();
    }

    /// The card with the code, or why there is none.
    fn code(&self, left: bool) -> View {
        View::Card(match &self.door {
            Door::Open(server) => Card::Code {
                url: server.url(),
                secret: self.phone.secret(),
                left,
            },
            Door::Failed(card) => card.clone(),
            Door::Closed => Card::NoPort,
        })
    }

    /// What a source set to `away` shows now, and the picture if it is one of
    /// the camera's.
    fn view(&self, away: Away) -> (View, Option<Arc<Shown>>) {
        let camera = |shown: Arc<Shown>| (View::Camera(shown.number), Some(shown));
        if !matches!(self.door, Door::Open(_)) {
            return (self.code(false), None);
        }
        match (self.phone.now(), away) {
            (Now::Live(shown), _) | (Now::Left(Some(shown)), Away::Last) => camera(shown),
            (Now::Nobody, _) => (self.code(false), None),
            (Now::Joined, Away::Code) => (View::Card(Card::Joined), None),
            (Now::Left(_), Away::Code) => (self.code(true), None),
            (Now::Joined | Now::Left(_), _) => (View::Nothing, None),
        }
    }

    fn draw<R: Read, W: Write>(
        &mut self,
        session: &mut PluginSession<R, W>,
        asked: Draw,
    ) -> Result<(), SdkError> {
        let picture = asked.picture;
        if !self.sources.iter().any(|source| source.picture == picture) {
            // A source where nothing was set.
            self.set(picture, Settings::read(&BTreeMap::new()));
        }
        let Some(place) = self.sources.iter().position(|one| one.picture == picture) else {
            return session.no_frame(asked);
        };
        let (view, shown) = self.view(self.sources[place].settings.away);
        if self.sources[place].drawn.as_ref() == Some(&view) {
            return session.no_frame(asked);
        }
        let made = match &view {
            View::Card(card) => card::draw(card),
            View::Nothing => Some(card::nothing()),
            View::Camera(_) => None,
        };
        self.sources[place].drawn = Some(view);
        let frame = shown.as_ref().map(|shown| &shown.frame).or(made.as_ref());
        match frame {
            Some(frame) => session.frame(asked, frame.width, frame.height, &frame.rgba),
            None => session.no_frame(asked),
        }
    }
}
