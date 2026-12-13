pub mod catalog;
pub mod protocol;
pub mod usb;

use crate::device::catalog::DisplayProfile;
use crate::device::protocol::HandshakeInfo;
use crate::error::AppResult;

/// Abstraction over the physical LCD transport so the engine is fully unit-testable.
pub trait DisplayTransport: Send {
    fn profile(&self) -> &DisplayProfile;
    fn handshake(&self) -> &HandshakeInfo;
    fn send_encoded_frame(&mut self, profile: &DisplayProfile, payload: &[u8]) -> AppResult<()>;
    fn set_backlight(&mut self, level: u32) -> AppResult<()>;
}
