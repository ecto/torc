//! Time synchronization from brain's time beacon.

/// Tracks offset between local clock and brain clock.
pub struct TimeSync {
    /// Offset to add to local time to get brain time (microseconds).
    offset_us: i64,
    /// Whether we've received at least one sync.
    synced: bool,
}

impl TimeSync {
    pub fn new() -> Self {
        Self {
            offset_us: 0,
            synced: false,
        }
    }

    /// Update from a received time beacon.
    pub fn on_beacon(&mut self, brain_time_us: u64, local_time_us: u64) {
        let new_offset = brain_time_us as i64 - local_time_us as i64;

        if self.synced {
            // Exponential moving average to smooth jitter
            self.offset_us = self.offset_us + (new_offset - self.offset_us) / 8;
        } else {
            self.offset_us = new_offset;
            self.synced = true;
        }
    }

    /// Convert local time to synchronized network time.
    pub fn network_time(&self, local_us: u64) -> u64 {
        (local_us as i64 + self.offset_us) as u64
    }

    pub fn is_synced(&self) -> bool {
        self.synced
    }
}

impl Default for TimeSync {
    fn default() -> Self {
        Self::new()
    }
}
