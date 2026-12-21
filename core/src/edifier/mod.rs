//! Experimental Edifier protocol discovery. No live device driver is registered.
//! Framing implementation uses captured NeoBuds Plus requests; incoming response
//! details, transport UUID and model-specific mode labels require validation.
pub mod wire;
