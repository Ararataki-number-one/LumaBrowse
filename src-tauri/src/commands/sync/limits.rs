//! Response deadline shared by interactive peer RPCs.

use std::time::Duration;

pub(super) const PEER_RPC_TIMEOUT: Duration = Duration::from_secs(20);
