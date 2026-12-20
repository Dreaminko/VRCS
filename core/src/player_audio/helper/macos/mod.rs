//! macOS privileged network-capture helper launched on demand via osascript.
//! Uses read-only /dev/bpf* capture and Mach VM key scanning for a single VRChat PID.

mod auth;
mod bpf_filter;
mod capture;
mod runner;
mod scan;

pub(crate) use runner::run;
