#![no_std]
#![forbid(unsafe_code)]
#[cfg(any(test, target_os = "none"))]
mod audio;
#[cfg(target_os = "none")]
mod board;
#[cfg(target_os = "none")]
mod buttons;
#[cfg(target_os = "none")]
mod display;
#[cfg(any(test, target_os = "none"))]
pub mod motion;
#[cfg(target_os = "none")]
pub use board::run;
#[cfg(test)]
mod tests;
