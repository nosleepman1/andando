use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use andando_core::AutonomyTier;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum SystemEvent {
    AgentTokenDelta {
        stream_id: String,
        delta: String,
        is_reasoning: bool,
    },
    AgentCompleted {
        agent_slug: String,
        model: String,
        timestamp: DateTime<Utc>,
    },
    ApprovalQueued {
        approval_id: String,
        title: String,
        tier: AutonomyTier,
        timestamp: DateTime<Utc>,
    },
    ApprovalDecided {
        approval_id: String,
        approved: bool,
        timestamp: DateTime<Utc>,
    },
    CronExecuted {
        job_id: String,
        job_name: String,
        status: String,
        timestamp: DateTime<Utc>,
    },
    WorkflowStepUpdated {
        run_id: String,
        workflow_id: String,
        step_id: String,
        agent_slug: String,
        status: String,
        message: String,
        timestamp: DateTime<Utc>,
    },
}

#[derive(Clone)]
pub struct RealtimeEventBus {
    sender: broadcast::Sender<SystemEvent>,
}

impl Default for RealtimeEventBus {
    fn default() -> Self {
        Self::new(128)
    }
}

impl RealtimeEventBus {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity.max(16));
        Self { sender }
    }

    pub fn publish(&self, event: SystemEvent) {
        let _ = self.sender.send(event);
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<SystemEvent> {
        self.sender.subscribe()
    }
}
