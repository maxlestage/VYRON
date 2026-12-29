//! What VYRON tells the desktop: one notification at a time, in the way of
//! each system. The next one takes the place of the last, and it is taken
//! back once the person is there, where the system lets it be.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::tell;
#[cfg(target_os = "macos")]
pub use macos::tell;
#[cfg(windows)]
pub use windows::tell;
