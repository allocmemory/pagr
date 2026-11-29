#![recursion_limit = "256"]
//! pagr-core: everything pagr does with Matrix, with no UI.
//!
//! The UI never awaits the network. It sends [`Cmd`]s and receives [`Event`]s.

pub mod device_flow;
pub mod directory;
pub mod engine;
pub mod model;
pub mod profiles;
pub mod secrets;
pub mod session;

pub use device_flow::{DeviceCode, DeviceLogin};
pub use engine::{Cmd, Engine, Event};
pub use matrix_sdk;
pub use matrix_sdk_ui::timeline::TimelineEventItemId as ItemId;
pub use session::Accounts;
