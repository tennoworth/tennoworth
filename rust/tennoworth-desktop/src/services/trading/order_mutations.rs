//! Who is allowed to change the account's orders, and one at a time.
//!
//! Five things mutate a WFM order: the reviewed batch plan, a single manual
//! edit, a delete, a bulk visibility toggle, and the automatic adjustment that
//! follows a completed sale. They reached the market by five different routes,
//! and only three of them took the session's plan guard. The other two - delete
//! and bulk visibility - took nothing, and the automatic adjustment took
//! nothing either, so a sale completing mid-batch could PATCH an order the
//! reviewed plan had already reconciled against, and a logout could scrub the
//! session and unlink the saved batch between an adjustment's read and its
//! write.
//!
//! This is the one place that authorizes them. It is deliberately thin: it
//! acquires the session's single guard and hands back the unlocked account, and
//! the caller performs its own send. It does not own the sends because they
//! differ in ways that matter (a batch persists between items, an adjustment
//! reads the orders first, a manual edit validates protection), and expressing
//! that as one method would either lose the differences or grow into the
//! abstraction the plan explicitly rules out.

use std::sync::Arc;
use std::time::{Duration, Instant};

use wfm_trading::orders::plan::PlanGuard;

use crate::contracts::command_error::CmdError;
use crate::services::wfm::session::WfmSession;

/// The account-mutation coordinator.
pub struct OrderMutations {
    session: Arc<WfmSession>,
}

impl OrderMutations {
    pub fn new(session: Arc<WfmSession>) -> Self {
        Self { session }
    }

    /// Authorize one mutation and hand back the account to perform it with.
    ///
    /// The guard is taken *before* the unlock check on purpose: a logout
    /// acquires the same guard, so holding it means the credential cannot be
    /// discarded between this check and the caller's send.
    pub fn begin(
        &self,
    ) -> Result<
        (
            AccountGuard<'_>,
            Arc<wfm_trading::orders::listing::Unlocked>,
        ),
        CmdError,
    > {
        let guard = self.begin_only()?;
        let unlocked = self.session.require_unlocked()?;
        Ok((guard, unlocked))
    }

    /// [`begin`](Self::begin) for work that happens on its own, such as the
    /// adjustment after a sale: another order change in progress is waited
    /// out for up to `limit`, since giving up would leave the sold listing
    /// unadjusted for good.
    pub fn begin_waiting(
        &self,
        limit: Duration,
    ) -> Result<
        (
            AccountGuard<'_>,
            Arc<wfm_trading::orders::listing::Unlocked>,
        ),
        CmdError,
    > {
        let guard = self.begin_only_waiting(limit)?;
        let unlocked = self.session.require_unlocked()?;
        Ok((guard, unlocked))
    }

    fn begin_only_waiting(&self, limit: Duration) -> Result<AccountGuard<'_>, CmdError> {
        let deadline = Instant::now() + limit;
        loop {
            match self.begin_only() {
                Err(error) if error.code == "busy" && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(200));
                }
                result => return result,
            }
        }
    }

    /// The guard alone, for a caller that already holds an account or needs to
    /// do its own error mapping - the batch plan resumes from an account it
    /// decrypted earlier, and the tailer has no account until it reads one.
    pub fn begin_only(&self) -> Result<AccountGuard<'_>, CmdError> {
        let guard = self
            .session
            .begin_plan()
            .ok_or_else(|| CmdError::of("busy", "Another order change is already running."))?;
        Ok(AccountGuard {
            session: &self.session,
            _guard: guard,
        })
    }
}

/// The account is held until this is dropped.
pub(crate) struct AccountGuard<'a> {
    session: &'a WfmSession,
    _guard: PlanGuard<'a>,
}

/// Every change to the account's orders holds this guard, so releasing it is
/// where the orders kept for the sign-in stop standing for the account. Kept,
/// a read from before an edit would price the in-game check against the old
/// listing. A refused or failed change forgets them too: its outcome on the
/// market can be unknown, and a fresh read costs one request.
impl Drop for AccountGuard<'_> {
    fn drop(&mut self) {
        if let Ok(signed_in) = self.session.require_signed_in() {
            signed_in.reads.forget_orders();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp_path(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ordermut-{}-{}-{}",
            std::process::id(),
            tag,
            N.fetch_add(1, Ordering::SeqCst)
        ));
        p
    }

    /// The invariant this type exists for: one account, one mutation at a time,
    /// whichever caller asks.
    #[test]
    fn a_second_caller_is_refused_while_one_holds_the_account() {
        let session = Arc::new(WfmSession::for_test(tmp_path("serialize")));
        let mutations = OrderMutations::new(Arc::clone(&session));

        let first = mutations.begin_only().expect("the batch takes the account");

        let refused = mutations
            .begin_only()
            .err()
            .expect("a completion mid-batch must not also mutate");
        assert_eq!(refused.code, "busy");
        assert!(
            refused.message.contains("order change"),
            "got {:?}",
            refused.message
        );

        drop(first);
        assert!(
            mutations.begin_only().is_ok(),
            "the account is released when the holder finishes"
        );
    }

    #[test]
    fn two_coordinators_on_one_session_contend_for_the_same_account() {
        let session = Arc::new(WfmSession::for_test(tmp_path("two-instances")));
        let listing = OrderMutations::new(Arc::clone(&session));
        let automatic = OrderMutations::new(Arc::clone(&session));
        let batch = listing.begin_only().unwrap();

        let refused = automatic.begin_only().err().unwrap();
        assert_eq!(refused.code, "busy");
        assert!(
            !refused.message.contains("automatic listing update"),
            "{}",
            refused.message
        );
        assert!(
            refused.message.contains("order change"),
            "{}",
            refused.message
        );

        drop(batch);
        assert!(automatic.begin_only().is_ok());
    }

    #[test]
    fn a_waiting_caller_takes_the_account_once_it_is_free() {
        let session = Arc::new(WfmSession::for_test(tmp_path("waiting")));
        let held = Arc::new(std::sync::Barrier::new(2));
        let holder = {
            let session = Arc::clone(&session);
            let held = Arc::clone(&held);
            std::thread::spawn(move || {
                let mutations = OrderMutations::new(session);
                let _guard = mutations.begin_only().unwrap();
                held.wait();
                std::thread::sleep(Duration::from_millis(400));
            })
        };
        held.wait();
        let automatic = OrderMutations::new(Arc::clone(&session));
        // Too short a wait still ends busy.
        let refused = automatic
            .begin_only_waiting(Duration::from_millis(50))
            .err()
            .unwrap();
        assert_eq!(refused.code, "busy");
        assert!(automatic.begin_only_waiting(Duration::from_secs(5)).is_ok());
        holder.join().unwrap();
    }

    fn signed_in_session(tag: &str) -> Arc<WfmSession> {
        let session = Arc::new(WfmSession::for_test(tmp_path(tag)));
        session.debug_set_unlocked(wfm_trading::orders::listing::Unlocked {
            jwt: "jwt.header.body.sig".into(),
            username: format!("ordermut-{tag}"),
            ingame_name: None,
            platform: "pc".into(),
            catalog: Arc::default(),
            id_to_item: Arc::default(),
        });
        session
    }

    fn listed_at(platinum: u64) -> market_domain::orders::OwnSellBook {
        market_domain::orders::OwnSellBook {
            orders: vec![market_domain::orders::OwnSellOrder {
                id: "order".into(),
                slug: "arcane_energize".into(),
                rank: Some(5),
                subtype: None,
                quantity: 1,
                platinum,
                per_trade: 1,
                visible: true,
                created_at: None,
            }],
            left_out: Vec::new(),
        }
    }

    #[test]
    fn a_change_to_the_orders_ends_the_reads_kept_before_it() {
        let session = signed_in_session("forget");
        let reads = Arc::clone(&session.require_signed_in().unwrap().reads);
        reads.start_read().keep(listed_at(30));
        let mutations = OrderMutations::new(Arc::clone(&session));

        let (guard, _unlocked) = mutations.begin().unwrap();
        assert!(reads.orders(Duration::MAX).is_some(), "kept while it runs");
        drop(guard);

        assert!(reads.orders(Duration::MAX).is_none());
        assert!(reads.whole_orders(Duration::MAX).is_none());
    }

    #[test]
    fn a_read_in_flight_across_a_change_to_the_orders_is_not_kept() {
        let session = signed_in_session("in-flight");
        let reads = Arc::clone(&session.require_signed_in().unwrap().reads);
        let mutations = OrderMutations::new(Arc::clone(&session));

        let read = reads.start_read();
        drop(mutations.begin().unwrap());
        read.keep(listed_at(30));
        assert!(reads.orders(Duration::MAX).is_none());
        assert!(reads.whole_orders(Duration::MAX).is_none());

        reads.start_read().keep(listed_at(60));
        assert_eq!(
            reads.orders(Duration::MAX).as_deref(),
            Some(&listed_at(60)),
            "a read started after the change is kept"
        );
        assert_eq!(
            reads.whole_orders(Duration::MAX).as_deref(),
            Some(&listed_at(60))
        );
    }

    /// Authorizing without a session is a typed refusal, not a panic - the
    /// caller surfaces `needs_login`/`needs_unlock` and the SPA opens its
    /// dialogs.
    #[test]
    fn authorizing_without_an_unlocked_session_is_typed() {
        let session = Arc::new(WfmSession::for_test(tmp_path("locked")));
        let mutations = OrderMutations::new(session);
        let error = mutations.begin().err().expect("no account to mutate with");
        assert!(
            matches!(error.code, "needs_login" | "needs_unlock"),
            "got {}",
            error.code
        );
    }
}
