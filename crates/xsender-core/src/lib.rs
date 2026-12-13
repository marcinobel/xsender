//! xsender core: everything a front end needs to drive a Grbl/grblHAL machine.
//!
//! * [`controller`] – connection, streaming, machine state, jobs.
//! * [`safety`] – pre-run checks, dry-run report, agent approvals.
//! * [`service`] – the operation catalogue shared by the CLI, MCP server and UI.
//! * [`rpc`] – the local daemon protocol so several front ends share one machine.

pub mod codes;
pub mod config;
pub mod controller;
pub mod fwinfo;
pub mod macros;
pub mod profiles;
pub mod ziplite;
pub mod generators;
pub mod safety;
pub mod service;
pub mod protocol;
pub mod rpc;
pub mod state;
mod status_polls;
mod stop;
pub mod transport;

pub mod sim;

pub use controller::{Controller, Event, JobSpec, RunOptions, ToolChangeMode};
pub use state::MachineState;
pub use service::{Origin, Service};
pub use transport::Target;
