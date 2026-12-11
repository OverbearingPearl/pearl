//! linux --- Landlock, the kernel's own unprivileged sandbox.
//!
//! Landlock lets a process restrict itself and every child it spawns, without
//! root. We build a ruleset in the child just before exec: reads are allowed
//! broadly, writes only under the workspace root. No container, no daemon.
//!
//! The network is the one thing this platform cannot say the way macOS says
//! it. Landlock's network rights are global and its port rules name a port
//! rather than an address, so "this machine only" has no spelling here: a
//! ruleset that handles the network denies every TCP bind and connect, the
//! loopback included (ADR 87). A launch nobody opened therefore has no
//! network at all, and `--allow-network` is what a command needs to reach
//! even a port on this machine.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::Child;

use landlock::{
    ABI, Access, AccessFs, AccessNet, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd,
    Ruleset, RulesetAttr, RulesetCreatedAttr,
};

use super::{Network, Policy};

/// What a launch is told when this kernel cannot shut the network.
///
/// A ruleset that cannot be built is a promise that cannot be kept, and the
/// one promise that must not degrade is the one that says the world is out: a
/// command that quietly runs with every socket open is worse than a command
/// that never starts.
const NO_NETWORK_CONFINEMENT: &str =
    "this kernel cannot confine the network (Landlock ABI 4 is required)";

/// The network access rights this launch's ruleset handles.
///
/// Handling them and adding no rule is the whole of the decision on this
/// platform: every TCP bind and connect is then denied. An open launch
/// handles none of them, which leaves the network as the kernel has it.
pub fn net_access(network: Network) -> BitFlags<AccessNet> {
    match network {
        Network::Loopback => AccessNet::from_all(ABI::V4),
        Network::Any => BitFlags::EMPTY,
    }
}

/// Spawn `program` under a Landlock ruleset applied in the child before exec.
pub fn spawn_confined(
    program: &str,
    args: &[String],
    policy: Policy,
    network: Network,
    root: &str,
    sink: super::Sink<'_>,
) -> io::Result<Child> {
    // The filesystem half asks for what it has always asked for; the network
    // half asks for ABI 4, which is where Landlock learned about sockets.
    let abi = match network {
        Network::Loopback => ABI::V4,
        Network::Any => ABI::V3,
    };
    let root = root.to_string();
    let mut command = std::process::Command::new(program);
    command.args(args).current_dir(&root);
    super::stdio(&mut command, sink)?;
    unsafe {
        command.pre_exec(move || {
            let ruleset = Ruleset::default();
            // Hard requirement, and only for a launch that shuts the network:
            // the ruleset is then either the one this launch promised or an
            // error, never a quieter one that lets a command reach the world.
            // An open launch asks for nothing the kernel may lack, so it keeps
            // the best effort it has always had.
            let ruleset = match network {
                Network::Loopback => ruleset.set_compatibility(CompatLevel::HardRequirement),
                Network::Any => ruleset,
            };
            let ruleset = ruleset
                .handle_access(AccessFs::from_all(abi))
                .map_err(|e| refused(network, e))?;
            let ruleset = if net_access(network).is_empty() {
                ruleset
            } else {
                ruleset
                    .handle_access(net_access(network))
                    .map_err(|e| refused(network, e))?
            };
            let ruleset = ruleset.create().map_err(|e| refused(network, e))?;
            // Reads everywhere.
            let ruleset = ruleset
                .add_rule(PathBeneath::new(
                    PathFd::new("/").map_err(to_io)?,
                    AccessFs::from_read(abi),
                ))
                .map_err(|e| refused(network, e))?;
            // The null device, for every policy: `2>/dev/null` writes nothing,
            // so refusing it fails a command that could not have changed
            // anything. The same goes for the descriptors a shell opens for
            // process substitution.
            let mut ruleset = ruleset;
            for device in [
                "/dev/null",
                "/dev/zero",
                "/dev/fd",
                "/dev/stdout",
                "/dev/stderr",
            ] {
                if let Ok(fd) = PathFd::new(device) {
                    ruleset = ruleset
                        .add_rule(PathBeneath::new(fd, AccessFs::from_all(abi)))
                        .map_err(|e| refused(network, e))?;
                }
            }
            // Writes only under the workspace root, when the policy allows.
            let ruleset = if policy == Policy::WorkspaceWrite {
                let mut r = ruleset
                    .add_rule(PathBeneath::new(
                        PathFd::new(&root).map_err(to_io)?,
                        AccessFs::from_all(abi),
                    ))
                    .map_err(|e| refused(network, e))?;
                // A repository that lives outside the tree -- a submodule or a
                // linked worktree -- is where a commit writes.
                for dir in crate::sandbox::repository_dirs(std::path::Path::new(&root)) {
                    if let Ok(fd) = PathFd::new(&dir) {
                        r = r
                            .add_rule(PathBeneath::new(fd, AccessFs::from_all(abi)))
                            .map_err(|e| refused(network, e))?;
                    }
                }
                // Scratch space: a script, a log, a compiler's intermediate.
                for dir in crate::sandbox::scratch_dirs() {
                    if let Ok(fd) = PathFd::new(&dir) {
                        r = r
                            .add_rule(PathBeneath::new(fd, AccessFs::from_all(abi)))
                            .map_err(|e| refused(network, e))?;
                    }
                }
                r
            } else {
                ruleset
            };
            ruleset.restrict_self().map_err(|e| refused(network, e))?;
            Ok(())
        });
    }
    command.spawn()
}

/// The error a launch ends with when its ruleset could not be built.
///
/// Under a shut network every failure here is the same failure -- the kernel
/// cannot keep the promise -- so the words name the requirement instead of
/// the syscall that refused it.
fn refused(network: Network, e: impl std::fmt::Display) -> io::Error {
    match network {
        Network::Loopback => io::Error::other(format!("{NO_NETWORK_CONFINEMENT}: {e}")),
        Network::Any => io::Error::other(e.to_string()),
    }
}

fn to_io(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
