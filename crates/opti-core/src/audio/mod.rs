//! Звукові пресети: фільтри, бібліотека, формат Equalizer APO, запис конфігу.

pub mod apo;
pub mod control;
pub mod denoise;
pub mod edit;
pub mod engine;
pub mod filter;
pub mod fx;
pub mod library;
pub mod switch;

pub use engine::Engine;
pub use filter::{auto_preamp, response_db, Filter, FilterKind, Response};
pub use library::{Category, Library, Preset, FLAT};
