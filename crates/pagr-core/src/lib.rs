//! pagr-core: everything pagr does with Matrix, with no UI.
//!
//! The UI never awaits the network. It sends [`Cmd`]s and receives [`Event`]s.

pub mod device_flow;
pub mod secrets;
pub mod session;

pub use device_flow::{DeviceCode, DeviceLogin};
pub use matrix_sdk;
pub use session::Accounts;
