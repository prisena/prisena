use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    CandidateAuditV1, CommitAcknowledgedV1, CommitCandidateV1, MAX_OPERATION_TERMINAL_HANDLES,
    candidate_audit_sha256,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CandidateRegistryError {
    DuplicateCandidate,
    UnknownCandidate,
    AuditMismatch,
    ClaimMismatch,
    OperationMismatch,
    CandidateAborted,
    DuplicateSubject,
    UnknownSubject,
    CapacityExceeded,
}

enum CandidateState<T> {
    Prepared(T),
    Committed {
        claim_id: String,
        session_id: String,
        subject_id: String,
        value: T,
    },
}

struct CandidateEntry<T> {
    operation_id: u64,
    audit: CandidateAuditV1,
    state: CandidateState<T>,
}

/// Worker-local candidate/subject state. It never publishes a host Session.
pub(crate) struct CandidateRegistry<T> {
    candidates: BTreeMap<String, CandidateEntry<T>>,
    subjects: BTreeMap<String, String>,
    sessions: BTreeMap<String, String>,
    used: BTreeSet<String>,
    used_subjects: BTreeSet<String>,
    used_sessions: BTreeSet<String>,
    aborted: BTreeMap<String, u64>,
    maximum: usize,
}

impl<T> Default for CandidateRegistry<T> {
    fn default() -> Self {
        Self {
            candidates: BTreeMap::new(),
            subjects: BTreeMap::new(),
            sessions: BTreeMap::new(),
            used: BTreeSet::new(),
            used_subjects: BTreeSet::new(),
            used_sessions: BTreeSet::new(),
            aborted: BTreeMap::new(),
            maximum: MAX_OPERATION_TERMINAL_HANDLES,
        }
    }
}

impl<T> CandidateRegistry<T> {
    pub(crate) fn with_maximum(maximum: usize) -> Self {
        Self {
            maximum,
            ..Self::default()
        }
    }

    pub(crate) fn prepare(
        &mut self,
        operation_id: u64,
        audit: CandidateAuditV1,
        value: T,
    ) -> Result<(), CandidateRegistryError> {
        if self.used.len() >= self.maximum {
            return Err(CandidateRegistryError::CapacityExceeded);
        }
        if !self.used.insert(audit.candidate_id.clone()) {
            return Err(CandidateRegistryError::DuplicateCandidate);
        }
        self.candidates.insert(
            audit.candidate_id.clone(),
            CandidateEntry {
                operation_id,
                audit,
                state: CandidateState::Prepared(value),
            },
        );
        Ok(())
    }

    pub(crate) fn commit(
        &mut self,
        operation_id: u64,
        request: &CommitCandidateV1,
        subject_id: String,
    ) -> Result<CommitAcknowledgedV1, CandidateRegistryError> {
        if self.aborted.contains_key(&request.candidate_id) {
            return Err(CandidateRegistryError::CandidateAborted);
        }
        let entry = self
            .candidates
            .get(&request.candidate_id)
            .ok_or(CandidateRegistryError::UnknownCandidate)?;
        if entry.operation_id != operation_id {
            return Err(CandidateRegistryError::OperationMismatch);
        }
        if candidate_audit_sha256(&entry.audit) != request.audit_sha256 {
            return Err(CandidateRegistryError::AuditMismatch);
        }
        match &entry.state {
            CandidateState::Committed {
                claim_id,
                session_id,
                subject_id: existing_subject,
                ..
            } => {
                if claim_id != &request.claim_id
                    || session_id != &request.session_id
                    || existing_subject != &subject_id
                {
                    return Err(CandidateRegistryError::ClaimMismatch);
                }
                return Ok(CommitAcknowledgedV1 {
                    candidate_id: request.candidate_id.clone(),
                    claim_id: request.claim_id.clone(),
                    session_id: request.session_id.clone(),
                    subject_id,
                });
            }
            CandidateState::Prepared(_) => {}
        }
        if self.used_subjects.contains(&subject_id)
            || self.used_sessions.contains(&request.session_id)
        {
            return Err(CandidateRegistryError::DuplicateSubject);
        }
        let entry = self
            .candidates
            .remove(&request.candidate_id)
            .ok_or(CandidateRegistryError::UnknownCandidate)?;
        let CandidateState::Prepared(value) = entry.state else {
            unreachable!("committed candidates returned above")
        };
        self.candidates.insert(
            request.candidate_id.clone(),
            CandidateEntry {
                operation_id,
                audit: entry.audit,
                state: CandidateState::Committed {
                    claim_id: request.claim_id.clone(),
                    session_id: request.session_id.clone(),
                    subject_id: subject_id.clone(),
                    value,
                },
            },
        );
        self.subjects
            .insert(subject_id.clone(), request.candidate_id.clone());
        self.sessions
            .insert(request.session_id.clone(), request.candidate_id.clone());
        self.used_subjects.insert(subject_id.clone());
        self.used_sessions.insert(request.session_id.clone());
        Ok(CommitAcknowledgedV1 {
            candidate_id: request.candidate_id.clone(),
            claim_id: request.claim_id.clone(),
            session_id: request.session_id.clone(),
            subject_id,
        })
    }

    pub(crate) fn committed_acknowledgement(
        &self,
        operation_id: u64,
        request: &CommitCandidateV1,
    ) -> Result<Option<CommitAcknowledgedV1>, CandidateRegistryError> {
        if self.aborted.contains_key(&request.candidate_id) {
            return Err(CandidateRegistryError::CandidateAborted);
        }
        let entry = self
            .candidates
            .get(&request.candidate_id)
            .ok_or(CandidateRegistryError::UnknownCandidate)?;
        if entry.operation_id != operation_id {
            return Err(CandidateRegistryError::OperationMismatch);
        }
        if candidate_audit_sha256(&entry.audit) != request.audit_sha256 {
            return Err(CandidateRegistryError::AuditMismatch);
        }
        match &entry.state {
            CandidateState::Prepared(_) => Ok(None),
            CandidateState::Committed {
                claim_id,
                session_id,
                subject_id,
                ..
            } if claim_id == &request.claim_id && session_id == &request.session_id => {
                Ok(Some(CommitAcknowledgedV1 {
                    candidate_id: request.candidate_id.clone(),
                    claim_id: request.claim_id.clone(),
                    session_id: session_id.clone(),
                    subject_id: subject_id.clone(),
                }))
            }
            CandidateState::Committed { .. } => Err(CandidateRegistryError::ClaimMismatch),
        }
    }

    pub(crate) fn abort(
        &mut self,
        operation_id: u64,
        candidate_id: &str,
    ) -> Result<Option<T>, CandidateRegistryError> {
        if let Some(aborted_operation) = self.aborted.get(candidate_id) {
            return if *aborted_operation == operation_id {
                Ok(None)
            } else {
                Err(CandidateRegistryError::OperationMismatch)
            };
        }
        let entry = self
            .candidates
            .remove(candidate_id)
            .ok_or(CandidateRegistryError::UnknownCandidate)?;
        if entry.operation_id != operation_id {
            self.candidates.insert(candidate_id.into(), entry);
            return Err(CandidateRegistryError::OperationMismatch);
        }
        let CandidateState::Prepared(value) = entry.state else {
            self.candidates.insert(candidate_id.into(), entry);
            return Err(CandidateRegistryError::ClaimMismatch);
        };
        self.aborted.insert(candidate_id.into(), operation_id);
        Ok(Some(value))
    }

    pub(crate) fn release(
        &mut self,
        operation_id: u64,
        subject_id: &str,
    ) -> Result<T, CandidateRegistryError> {
        let candidate_id = self
            .subjects
            .remove(subject_id)
            .ok_or(CandidateRegistryError::UnknownSubject)?;
        let entry = self
            .candidates
            .remove(&candidate_id)
            .ok_or(CandidateRegistryError::UnknownCandidate)?;
        if entry.operation_id != operation_id {
            self.subjects
                .insert(subject_id.into(), candidate_id.clone());
            self.candidates.insert(candidate_id, entry);
            return Err(CandidateRegistryError::OperationMismatch);
        }
        let CandidateState::Committed {
            session_id,
            subject_id: committed_subject,
            value,
            ..
        } = entry.state
        else {
            return Err(CandidateRegistryError::ClaimMismatch);
        };
        if committed_subject != subject_id {
            return Err(CandidateRegistryError::ClaimMismatch);
        }
        self.sessions.remove(&session_id);
        Ok(value)
    }

    pub(crate) fn subject_for_session(&self, session_id: &str) -> Option<T>
    where
        T: Clone,
    {
        let candidate_id = self.sessions.get(session_id)?;
        let entry = self.candidates.get(candidate_id)?;
        match &entry.state {
            CandidateState::Committed { value, .. } => Some(value.clone()),
            CandidateState::Prepared(_) => None,
        }
    }

    pub(crate) fn prepared_count(&self) -> usize {
        self.candidates
            .values()
            .filter(|entry| matches!(entry.state, CandidateState::Prepared(_)))
            .count()
    }

    pub(crate) fn committed_count(&self) -> usize {
        self.subjects.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::Sha256Digest;

    fn audit(id: &str) -> CandidateAuditV1 {
        CandidateAuditV1 {
            candidate_id: id.into(),
            current_arena_bytes: "10".into(),
            whole_subject_bytes: "20".into(),
            accounting_sha256: Sha256Digest("1".repeat(64)),
        }
    }

    #[test]
    fn exact_commit_is_idempotent_but_wrong_claim_abort_and_duplicate_subject_fail() {
        let mut registry = CandidateRegistry::default();
        let first = audit("candidate-1");
        registry.prepare(7, first.clone(), "value-1").unwrap();
        let commit = CommitCandidateV1 {
            candidate_id: first.candidate_id.clone(),
            audit_sha256: candidate_audit_sha256(&first),
            claim_id: "claim-1".into(),
            session_id: "session-1".into(),
        };
        assert_eq!(
            registry.committed_acknowledgement(8, &commit),
            Err(CandidateRegistryError::OperationMismatch)
        );
        let acknowledgement = registry.commit(7, &commit, "subject-1".into()).unwrap();
        assert_eq!(acknowledgement.subject_id, "subject-1");
        assert_eq!(
            registry.commit(7, &commit, "subject-1".into()).unwrap(),
            acknowledgement
        );
        let mut wrong = commit.clone();
        wrong.claim_id = "claim-2".into();
        assert_eq!(
            registry.commit(7, &wrong, "subject-1".into()),
            Err(CandidateRegistryError::ClaimMismatch)
        );
        assert_eq!(
            registry.abort(7, "candidate-1"),
            Err(CandidateRegistryError::ClaimMismatch)
        );

        let second = audit("candidate-2");
        registry.prepare(8, second.clone(), "value-2").unwrap();
        let second_digest = candidate_audit_sha256(&second);
        assert_eq!(
            registry.commit(
                8,
                &CommitCandidateV1 {
                    candidate_id: second.candidate_id,
                    audit_sha256: second_digest,
                    claim_id: "claim-2".into(),
                    session_id: "session-2".into(),
                },
                "subject-1".into(),
            ),
            Err(CandidateRegistryError::DuplicateSubject)
        );
        assert_eq!(
            registry.release(8, "subject-1"),
            Err(CandidateRegistryError::OperationMismatch)
        );
        assert_eq!(registry.release(7, "subject-1").unwrap(), "value-1");
        assert_eq!(
            registry.prepare(7, audit("candidate-1"), "replacement"),
            Err(CandidateRegistryError::DuplicateCandidate)
        );
        let third = audit("candidate-3");
        registry.prepare(9, third.clone(), "value-3").unwrap();
        assert_eq!(
            registry.commit(
                9,
                &CommitCandidateV1 {
                    candidate_id: third.candidate_id.clone(),
                    audit_sha256: candidate_audit_sha256(&third),
                    claim_id: "claim-3".into(),
                    session_id: "session-1".into(),
                },
                "subject-3".into(),
            ),
            Err(CandidateRegistryError::DuplicateSubject)
        );
    }

    #[test]
    fn abort_is_exact_and_repeated_delivery_is_a_noop() {
        let mut registry = CandidateRegistry::default();
        registry.prepare(9, audit("candidate-1"), 7).unwrap();
        assert_eq!(
            registry.abort(10, "candidate-1"),
            Err(CandidateRegistryError::OperationMismatch)
        );
        assert_eq!(registry.abort(9, "candidate-1").unwrap(), Some(7));
        assert_eq!(registry.abort(9, "candidate-1").unwrap(), None);
        assert_eq!(
            registry.prepare(9, audit("candidate-1"), 8),
            Err(CandidateRegistryError::DuplicateCandidate)
        );
    }
}
