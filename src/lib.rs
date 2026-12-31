//! Shows the camera of a phone as a source of an OpenRecord scene. The phone
//! needs its browser only: it scans the code shown in the source, over the
//! local network.

#![deny(unsafe_code)]

pub mod card;
pub mod decode;
pub mod identity;
pub mod network;
pub mod phone;
pub mod plugin;
pub mod server;
pub mod settings;
pub mod sound;
pub mod wire;
