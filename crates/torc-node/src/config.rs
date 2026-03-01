//! Over-the-wire role assignment.

use torc_protocol::{NodeId, RoleAssignment};

/// Tracks role assignment state for this node.
pub struct RoleReceiver {
    node_id: NodeId,
    assigned: bool,
}

impl RoleReceiver {
    pub fn new(node_id: NodeId) -> Self {
        Self {
            node_id,
            assigned: false,
        }
    }

    /// Check if an assignment message is for us.
    pub fn check<'a>(&mut self, assignment: &'a RoleAssignment) -> Option<&'a RoleAssignment> {
        if assignment.target == self.node_id {
            self.assigned = true;
            Some(assignment)
        } else {
            None
        }
    }

    pub fn is_assigned(&self) -> bool {
        self.assigned
    }
}
