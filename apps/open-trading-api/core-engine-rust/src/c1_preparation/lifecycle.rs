//! Durable C1 control state. Epoch transitions are explicit; requirements
//! revisions never re-anchor input.
use super::{
    observation::Anchors,
    requirements::{Checked, Unavailable},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub schema_version: u8,
    pub epoch_id: String,
    pub activated_at_ms: i64,
    pub reason: String,
    pub policy_revision: String,
    pub requirements_revision: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation_context: Option<Context>,
    #[serde(default)]
    pub anchors: Anchors,
}
#[derive(Debug, Clone, Copy)]
pub enum Event {
    ExplicitStart {
        was_enabled: bool,
        accepted: bool,
    },
    Bootstrap {
        enabled: bool,
    },
    #[allow(dead_code)]
    RunNow,
    #[allow(dead_code)]
    KillSwitch,
    #[allow(dead_code)]
    RetryRelease,
    RequirementsChanged,
}
impl Candidate {
    pub fn transition(
        &mut self,
        event: Event,
        epoch: &str,
        now: i64,
        policy: &str,
        requirements: &str,
    ) -> Checked<bool> {
        let reason = match event {
            Event::ExplicitStart {
                accepted: false, ..
            } => return Err(Unavailable::InvalidInput),
            Event::ExplicitStart {
                was_enabled: false, ..
            } => Some("explicit_start"),
            Event::Bootstrap { enabled: true } if self.observation_context.is_none() => {
                Some("legacy_migration")
            }
            Event::RequirementsChanged => {
                if let Some(c) = self.observation_context.as_mut() {
                    if c.requirements_revision != requirements {
                        c.requirements_revision = requirements.into();
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            _ => None,
        };
        if let Some(reason) = reason {
            self.observation_context = Some(Context {
                schema_version: 1,
                epoch_id: epoch.into(),
                activated_at_ms: now,
                reason: reason.into(),
                policy_revision: policy.into(),
                requirements_revision: requirements.into(),
            });
            self.anchors = Anchors::default();
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
impl Candidate {
    /// Called under the same owner lock as durable publication. A response from a
    /// previous start or requirements revision cannot establish a new anchor.
    pub fn accept_anchor(
        &mut self,
        epoch: &str,
        revision: &str,
        source: &super::observation::SourceIdentity,
        first_ns: i128,
        generation: String,
    ) -> Checked<bool> {
        let context = self
            .observation_context
            .as_ref()
            .ok_or(Unavailable::ObservationStartPending)?;
        if context.epoch_id != epoch || context.requirements_revision != revision {
            return Err(Unavailable::Generation);
        }
        self.anchors
            .accept(source, context.activated_at_ms, first_ns, generation)
    }
}
