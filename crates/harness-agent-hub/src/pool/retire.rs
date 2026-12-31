//! Ends the processes of an agent version that was replaced (`crate::managed`).

use std::path::Path;
use std::sync::atomic::Ordering;

use harness_core_api::AgentRuntimeState;

use super::{AgentPool, Slot, SlotKey};

impl AgentPool {
    /// Stops the idle processes whose program is `old`. Returns how many are still in a turn.
    pub(crate) async fn retire(&self, old: impl Fn(&Path) -> bool) -> usize {
        let mut slots = self.shared.slots.lock().await;
        let keys: Vec<SlotKey> = slots
            .iter()
            .filter(|(_, slot)| slot.busy == 0 && old(&slot.program))
            .map(|(key, _)| key.clone())
            .collect();
        let idle: Vec<(SlotKey, Slot)> = keys
            .into_iter()
            .filter_map(|key| slots.remove(&key).map(|slot| (key, slot)))
            .collect();
        let busy = slots.values().filter(|slot| old(&slot.program)).count();
        drop(slots);
        for (key, slot) in idle {
            let pid = slot.connection.pid();
            slot.connection.shutdown().await;
            self.emit_runtime(&key.0, AgentRuntimeState::Stopped, pid);
        }
        busy
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shared.shutting_down.load(Ordering::SeqCst)
    }
}
