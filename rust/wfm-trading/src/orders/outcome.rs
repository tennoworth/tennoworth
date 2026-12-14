use wfm_client::governor::AccessError;

use crate::orders::pending::{STATUS_ERROR, STATUS_OK, STATUS_PENDING, STATUS_UNCERTAIN};

/// The distinction that matters is between [`Self::Deferred`] and
/// [`Self::Uncertain`]: a deferred request never reached the market and can be
/// offered again, while an uncertain one may already have been applied and needs
/// reconciliation first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationOutcome {
    Applied,
    /// The market refused it. Retrying the same request changes nothing.
    Rejected,
    /// Never dispatched - the governor refused, or the attempt was abandoned
    /// before it went out. Safe to offer again.
    Deferred,
    /// May or may not have been applied. Needs reconciliation, never a blind
    /// resend.
    Uncertain,
}

impl MutationOutcome {
    /// Pinned by `tests/fixtures/wfm-access/outcomes.json` and read by the frontend.
    pub fn status_str(self) -> &'static str {
        match self {
            Self::Applied => STATUS_OK,
            Self::Rejected => STATUS_ERROR,
            Self::Deferred => STATUS_PENDING,
            Self::Uncertain => STATUS_UNCERTAIN,
        }
    }
}

impl From<&AccessError> for MutationOutcome {
    /// `Cancelled` is deferred rather than rejected: the request was abandoned
    /// before dispatch, so there is nothing to retry *and* nothing that landed.
    /// The governor already narrows an ambiguous `Transport` failure to
    /// `UncertainMutation`, so what reaches here never went out.
    fn from(error: &AccessError) -> Self {
        match error {
            AccessError::UncertainMutation => Self::Uncertain,
            AccessError::Cancelled
            | AccessError::Busy
            | AccessError::Cooldown(_)
            | AccessError::Paused(_)
            | AccessError::Transport
            | AccessError::Persistence => Self::Deferred,
            // A malformed request or a rejected one will be rejected again.
            AccessError::InvalidPolicy | AccessError::InvalidRequest => Self::Rejected,
            AccessError::Http(_) => Self::Rejected,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_strings_are_the_ones_the_fixture_pins() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/wfm-access/outcomes.json"
        ))
        .unwrap();

        assert_eq!(
            MutationOutcome::Deferred.status_str(),
            fixture["pending"]["status"]
        );
        assert_eq!(
            MutationOutcome::Uncertain.status_str(),
            fixture["uncertain_mutation"]["status"]
        );
        assert_eq!(MutationOutcome::Applied.status_str(), "ok");
        assert_eq!(MutationOutcome::Rejected.status_str(), "error");
    }

    #[test]
    fn a_governor_refusal_is_classified_by_what_it_means_for_the_send() {
        assert_eq!(
            MutationOutcome::from(&AccessError::UncertainMutation),
            MutationOutcome::Uncertain
        );
        for error in [
            AccessError::Cancelled,
            AccessError::Busy,
            AccessError::Cooldown(30),
            AccessError::Paused("maintenance".into()),
            AccessError::Transport,
            AccessError::Persistence,
        ] {
            assert_eq!(
                MutationOutcome::from(&error),
                MutationOutcome::Deferred,
                "{error:?} leaves the request unsent"
            );
        }
        for error in [
            AccessError::InvalidPolicy,
            AccessError::InvalidRequest,
            AccessError::Http(400),
            AccessError::Http(403),
        ] {
            assert_eq!(
                MutationOutcome::from(&error),
                MutationOutcome::Rejected,
                "{error:?} will be refused again"
            );
        }
    }
}
