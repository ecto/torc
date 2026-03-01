//! Record all TORC traffic to disk for replay and debugging.

// TODO: Subscribe to all topics, write frames to a binary log file.
// Format: sequence of (timestamp_us: u64, topic_id: u16, payload_len: u32, payload: [u8])
// Can be replayed through `torc monitor --replay <file>`.
