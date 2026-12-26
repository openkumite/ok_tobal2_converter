//! Platform-independent readers for Tobal 2 resources from the player's disc.
//! Disable default features to use just these readers without the desktop CLI.
pub mod action;
pub mod attacks;
pub mod backdrop;
pub mod blocks;
pub mod bodies;
pub mod cpu;
pub mod echo;
pub mod face;
pub mod font;
pub mod geometry;
pub mod items;
pub mod media;
pub mod motion;
pub mod movie;
pub mod play;
pub mod quest;
pub mod reaction;
pub mod replay;
#[cfg(feature = "rig")]
pub mod rig;
pub mod rle;
pub mod roster;
pub mod rules;
pub mod score;
pub mod shots;
pub mod sound;
pub mod staff;
pub mod texture;

pub mod vram;
pub mod xa;
