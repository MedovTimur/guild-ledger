#![no_std]

use core::cell::RefCell;
use sails_rs::prelude::*;

const MAX_MEMBERS: usize = 32;
const MAX_BUCKETS: usize = 16;
const MAX_AUDIT: usize = 32;

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuildError {
    AlreadyMember,
    MemberLimitReached,
    MemberNotFound,
    BucketNotFound,
    InsufficientBudget,
    InvalidAmount,
    Unauthorized,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuildRole {
    Founder,
    Steward,
    Builder,
    Guest,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberProfile {
    pub account: ActorId,
    pub handle: String,
    pub role: GuildRole,
    pub reputation: u32,
    pub joined_at: u32,
    pub active: bool,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreasuryBucket {
    pub id: u32,
    pub label: String,
    pub budget: u128,
    pub spent: u128,
    pub steward: ActorId,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantReceipt {
    pub bucket_id: u32,
    pub recipient: ActorId,
    pub amount: u128,
    pub memo: String,
    pub block: u32,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuildSnapshot {
    pub founder: ActorId,
    pub members: u32,
    pub active_members: u32,
    pub buckets: u32,
    pub total_budget: u128,
    pub total_spent: u128,
    pub audit_records: u32,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditAction {
    MemberJoined,
    RoleChanged,
    ReputationChanged,
    BucketOpened,
    GrantIssued,
}

#[sails_rs::sails_type]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRecord {
    pub actor: ActorId,
    pub action: AuditAction,
    pub block: u32,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct GuildState {
    pub founder: ActorId,
    pub next_bucket_id: u32,
    pub members: Vec<MemberProfile>,
    pub buckets: Vec<TreasuryBucket>,
    pub grants: Vec<GrantReceipt>,
    pub audit: Vec<AuditRecord>,
}

impl GuildState {
    pub fn new(founder: ActorId, handle: String) -> Self {
        let founder_profile = MemberProfile {
            account: founder,
            handle,
            role: GuildRole::Founder,
            reputation: 100,
            joined_at: Syscall::block_height(),
            active: true,
        };

        Self {
            founder,
            next_bucket_id: 1,
            members: vec![founder_profile],
            buckets: Vec::new(),
            grants: Vec::new(),
            audit: Vec::new(),
        }
    }

    fn push_audit(&mut self, action: AuditAction, note: String) {
        if self.audit.len() == MAX_AUDIT {
            self.audit.remove(0);
        }
        self.audit.push(AuditRecord {
            actor: Syscall::message_source(),
            action,
            block: Syscall::block_height(),
            note,
        });
    }

    fn member_index(&self, account: ActorId) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.account == account)
    }

    fn bucket_index(&self, bucket_id: u32) -> Option<usize> {
        self.buckets
            .iter()
            .position(|bucket| bucket.id == bucket_id)
    }

    fn ensure_founder(&self) -> Result<(), GuildError> {
        if Syscall::message_source() == self.founder {
            Ok(())
        } else {
            Err(GuildError::Unauthorized)
        }
    }

    fn ensure_steward_for(&self, bucket: &TreasuryBucket) -> Result<(), GuildError> {
        let caller = Syscall::message_source();
        if caller == self.founder || caller == bucket.steward {
            Ok(())
        } else {
            Err(GuildError::Unauthorized)
        }
    }

    fn snapshot(&self) -> GuildSnapshot {
        let total_budget = self.buckets.iter().map(|bucket| bucket.budget).sum();
        let total_spent = self.buckets.iter().map(|bucket| bucket.spent).sum();
        let active_members = self.members.iter().filter(|member| member.active).count() as u32;

        GuildSnapshot {
            founder: self.founder,
            members: self.members.len() as u32,
            active_members,
            buckets: self.buckets.len() as u32,
            total_budget,
            total_spent,
            audit_records: self.audit.len() as u32,
        }
    }
}

impl Default for GuildState {
    fn default() -> Self {
        Self::new(ActorId::zero(), "founder".to_string())
    }
}

pub struct Audit<'a> {
    state: &'a RefCell<GuildState>,
}

impl<'a> Audit<'a> {
    pub fn new(state: &'a RefCell<GuildState>) -> Self {
        Self { state }
    }
}

#[sails_rs::service]
impl Audit<'_> {
    #[export(route = "Version")]
    pub fn version(&self) -> String {
        "guild-ledger/1.0.0-idl-fixture".to_string()
    }

    #[export(route = "Snapshot")]
    pub fn snapshot(&self) -> GuildSnapshot {
        self.state.borrow().snapshot()
    }

    #[export(route = "AuditTrail")]
    pub fn audit_trail(&self, limit: u32) -> Vec<AuditRecord> {
        let state = self.state.borrow();
        let len = state.audit.len();
        let limit = (limit as usize).min(len);
        state.audit[len - limit..].to_vec()
    }
}

#[sails_rs::sails_type]
#[sails_rs::event]
pub enum MemberEvents {
    Joined {
        account: ActorId,
        handle: String,
    },
    RoleChanged {
        account: ActorId,
        role: GuildRole,
    },
    ReputationChanged {
        account: ActorId,
        delta: i32,
        reputation: u32,
    },
}

pub struct Members<'a> {
    state: &'a RefCell<GuildState>,
}

impl<'a> Members<'a> {
    pub fn new(state: &'a RefCell<GuildState>) -> Self {
        Self { state }
    }
}

#[sails_rs::service(events = MemberEvents, extends = Audit<'a>)]
impl<'a> Members<'a> {
    #[export(unwrap_result, route = "Join")]
    pub fn join(&mut self, handle: String) -> Result<MemberProfile, GuildError> {
        let caller = Syscall::message_source();
        let block = Syscall::block_height();
        let mut state = self.state.borrow_mut();

        if state.member_index(caller).is_some() {
            return Err(GuildError::AlreadyMember);
        }
        if state.members.len() == MAX_MEMBERS {
            return Err(GuildError::MemberLimitReached);
        }

        let profile = MemberProfile {
            account: caller,
            handle: handle.clone(),
            role: GuildRole::Guest,
            reputation: 1,
            joined_at: block,
            active: true,
        };
        state.members.push(profile.clone());
        state.push_audit(AuditAction::MemberJoined, handle.clone());
        self.emit_event(MemberEvents::Joined {
            account: caller,
            handle,
        })
        .expect("event emission failed");
        Ok(profile)
    }

    #[export(unwrap_result, route = "SetRole")]
    pub fn set_role(
        &mut self,
        account: ActorId,
        role: GuildRole,
    ) -> Result<MemberProfile, GuildError> {
        let mut state = self.state.borrow_mut();
        state.ensure_founder()?;
        let index = state
            .member_index(account)
            .ok_or(GuildError::MemberNotFound)?;
        state.members[index].role = role.clone();
        let profile = state.members[index].clone();
        state.push_audit(AuditAction::RoleChanged, profile.handle.clone());
        self.emit_event(MemberEvents::RoleChanged { account, role })
            .expect("event emission failed");
        Ok(profile)
    }

    #[export(unwrap_result, route = "AdjustReputation")]
    pub fn adjust_reputation(
        &mut self,
        account: ActorId,
        delta: i32,
    ) -> Result<MemberProfile, GuildError> {
        let mut state = self.state.borrow_mut();
        state.ensure_founder()?;
        let index = state
            .member_index(account)
            .ok_or(GuildError::MemberNotFound)?;
        let current = state.members[index].reputation as i32;
        state.members[index].reputation = current.saturating_add(delta).max(0) as u32;
        let profile = state.members[index].clone();
        state.push_audit(AuditAction::ReputationChanged, profile.handle.clone());
        self.emit_event(MemberEvents::ReputationChanged {
            account,
            delta,
            reputation: profile.reputation,
        })
        .expect("event emission failed");
        Ok(profile)
    }

    #[export(route = "List")]
    pub fn list(&self) -> Vec<MemberProfile> {
        self.state.borrow().members.clone()
    }
}

impl<'a> From<Members<'a>> for Audit<'a> {
    fn from(value: Members<'a>) -> Self {
        Audit::new(value.state)
    }
}

#[sails_rs::sails_type]
#[sails_rs::event]
pub enum TreasuryEvents {
    BucketOpened {
        bucket_id: u32,
        label: String,
        budget: u128,
    },
    GrantIssued {
        bucket_id: u32,
        recipient: ActorId,
        amount: u128,
    },
}

pub struct Treasury<'a> {
    state: &'a RefCell<GuildState>,
}

impl<'a> Treasury<'a> {
    pub fn new(state: &'a RefCell<GuildState>) -> Self {
        Self { state }
    }
}

#[sails_rs::service(events = TreasuryEvents, extends = Audit<'a>)]
impl<'a> Treasury<'a> {
    #[export(unwrap_result, route = "OpenBucket")]
    pub fn open_bucket(
        &mut self,
        label: String,
        budget: u128,
        steward: ActorId,
    ) -> Result<TreasuryBucket, GuildError> {
        if budget == 0 {
            return Err(GuildError::InvalidAmount);
        }

        let mut state = self.state.borrow_mut();
        state.ensure_founder()?;
        if state.buckets.len() == MAX_BUCKETS {
            return Err(GuildError::BucketNotFound);
        }
        if state.member_index(steward).is_none() {
            return Err(GuildError::MemberNotFound);
        }

        let bucket = TreasuryBucket {
            id: state.next_bucket_id,
            label: label.clone(),
            budget,
            spent: 0,
            steward,
        };
        state.next_bucket_id += 1;
        state.buckets.push(bucket.clone());
        state.push_audit(AuditAction::BucketOpened, label.clone());
        self.emit_event(TreasuryEvents::BucketOpened {
            bucket_id: bucket.id,
            label,
            budget,
        })
        .expect("event emission failed");
        Ok(bucket)
    }

    #[export(unwrap_result, route = "IssueGrant")]
    pub fn issue_grant(
        &mut self,
        bucket_id: u32,
        recipient: ActorId,
        amount: u128,
        memo: String,
    ) -> Result<GrantReceipt, GuildError> {
        if amount == 0 {
            return Err(GuildError::InvalidAmount);
        }

        let mut state = self.state.borrow_mut();
        if state.member_index(recipient).is_none() {
            return Err(GuildError::MemberNotFound);
        }
        let index = state
            .bucket_index(bucket_id)
            .ok_or(GuildError::BucketNotFound)?;
        state.ensure_steward_for(&state.buckets[index])?;
        let remaining = state.buckets[index].budget - state.buckets[index].spent;
        if remaining < amount {
            return Err(GuildError::InsufficientBudget);
        }

        state.buckets[index].spent += amount;
        let receipt = GrantReceipt {
            bucket_id,
            recipient,
            amount,
            memo: memo.clone(),
            block: Syscall::block_height(),
        };
        state.grants.push(receipt.clone());
        state.push_audit(AuditAction::GrantIssued, memo);
        self.emit_event(TreasuryEvents::GrantIssued {
            bucket_id,
            recipient,
            amount,
        })
        .expect("event emission failed");
        Ok(receipt)
    }

    #[export(route = "Buckets")]
    pub fn buckets(&self) -> Vec<TreasuryBucket> {
        self.state.borrow().buckets.clone()
    }

    #[export(route = "GrantHistory")]
    pub fn grant_history(&self, recipient: Option<ActorId>) -> Vec<GrantReceipt> {
        self.state
            .borrow()
            .grants
            .iter()
            .filter(|grant| recipient.map_or(true, |account| grant.recipient == account))
            .cloned()
            .collect()
    }
}

impl<'a> From<Treasury<'a>> for Audit<'a> {
    fn from(value: Treasury<'a>) -> Self {
        Audit::new(value.state)
    }
}

pub struct Program {
    state: RefCell<GuildState>,
}

#[sails_rs::program]
impl Program {
    pub fn create(founder_handle: String) -> Self {
        Self {
            state: RefCell::new(GuildState::new(Syscall::message_source(), founder_handle)),
        }
    }

    pub fn seeded(founder: ActorId, founder_handle: String) -> Self {
        Self {
            state: RefCell::new(GuildState::new(founder, founder_handle)),
        }
    }

    pub fn audit(&self) -> Audit<'_> {
        Audit::new(&self.state)
    }

    pub fn members(&self) -> Members<'_> {
        Members::new(&self.state)
    }

    pub fn treasury(&self) -> Treasury<'_> {
        Treasury::new(&self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sails_rs::gstd::services::Service as _;

    fn actor(n: u64) -> ActorId {
        ActorId::from(n)
    }

    #[test]
    fn members_and_treasury_share_audit_mixin_state() {
        Syscall::with_message_source(actor(1));
        Syscall::with_block_height(10);
        let state = RefCell::new(GuildState::new(actor(1), "root".to_string()));

        Syscall::with_message_source(actor(2));
        let mut members = Members::new(&state).expose(2);
        let joined = members.join("alice".to_string()).unwrap();
        assert_eq!(actor(2), joined.account);

        Syscall::with_message_source(actor(1));
        let promoted = members.set_role(actor(2), GuildRole::Steward).unwrap();
        assert_eq!(GuildRole::Steward, promoted.role);

        let mut treasury = Treasury::new(&state).expose(3);
        let bucket = treasury
            .open_bucket("builders".to_string(), 1_000, actor(2))
            .unwrap();
        assert_eq!(1, bucket.id);

        Syscall::with_message_source(actor(2));
        let receipt = treasury
            .issue_grant(1, actor(2), 250, "first milestone".to_string())
            .unwrap();
        assert_eq!(250, receipt.amount);

        let audit = Audit::new(&state).expose(1);
        let snapshot = audit.snapshot();
        assert_eq!(2, snapshot.members);
        assert_eq!(1, snapshot.buckets);
        assert_eq!(250, snapshot.total_spent);
        assert_eq!(4, audit.audit_trail(10).len());
    }
}
