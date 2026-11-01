//! Native observation witnesses. No locator or object identity crosses IPC.
use super::*;

/// A move-only, paid snapshot of exactly one observed row. Comparing all
/// fields avoids hash collisions and makes the cache key independent of paths.
pub(crate) struct EntryWitness {
    pub view: BrowserViewRef,
    pub display: BrowserDisplayId,
    pub directory: DirectoryBinding,
    pub binding: Option<BindingRevision>,
    pub native: NativeEntry,
    pub evidence: ObservationEvidence,
    pub rule_version: [u8; 32],
    pub locator: BoundedLocator,
    pub local_directory: Option<prisena_format_plugin_host::root_handle::DirectoryWitness>,
    _payment: Reservation,
}

impl EntryWitness {
    pub fn retained_owner(&self) -> Arc<dyn Send + Sync> {
        Arc::new(self._payment.clone())
    }
}

pub(crate) struct RecognitionWork {
    pub entry: EntryWitness,
    _operation: Reservation,
}

pub(crate) struct RecognitionStep {
    pub work: Option<RecognitionWork>,
    pub progressed: bool,
}

impl<D: NamespaceDriver> Lease<D> {
    fn recognition_candidate(&self) -> Option<&super::super::projection::Resident> {
        if self.traits.endpoint == EndpointKind::Hdfs
            || self.released
            || self.rebound
            || !self.receipt_delivered
            || (self.calibration == BrowserCalibrationMode::ExplicitAndManualOnly
                && self.interest != BrowserInterest::ForegroundDirect)
        {
            return None;
        }
        self.projection.rows.iter().find(|r| {
            r.visible
                && !r.uncertain
                && (r.pinned || self.recognition_window.contains(&r.wire.display_id))
                && matches!(r.wire.recognition, BrowserRecognition::Unknown)
        })
    }
}

impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    /// Candidate-driven wake, including the existing shared rate window. No
    /// speculative worker is spawned when the visible/pinned rows are settled.
    pub fn recognition_deadline(&self, owner: &NativeOwner, view: &BrowserViewRef) -> Option<Tick> {
        let lease = &self.leases[self.lease_index(owner, view).ok()?];
        lease.recognition_candidate()?;
        let account =
            Account::observation(&lease.projection.directory, lease.traits.binding.as_ref());
        Some(self.scheduler.rate_ready_at(
            &account,
            BrowserInterest::BackgroundRecognition,
            self.clock.now(),
        ))
    }
    pub fn set_recognition_rules(&mut self, version: [u8; 32]) -> Result<(), BrowserFailure> {
        if self.recognition_rules == version {
            return Ok(());
        }
        self.recognition_rules = version;
        for i in 0..self.leases.len() {
            if self.leases[i].released {
                continue;
            }
            for row in &mut self.leases[i].projection.rows {
                row.wire.recognition = BrowserRecognition::Unknown;
            }
            self.publish(i)?;
        }
        Ok(())
    }

    pub fn entry_witness(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
        entry: &BrowserDisplayId,
    ) -> Result<EntryWitness, BrowserCommandRefusal> {
        self.prepare_entry_witness(owner, view, entry)?
    }

    /// Outer errors refuse lease resolution or resource acquisition; inner
    /// errors preserve deterministic exclusion of unusable witnesses/locators.
    fn prepare_entry_witness(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
        entry: &BrowserDisplayId,
    ) -> Result<Result<EntryWitness, BrowserCommandRefusal>, BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        let lease = &self.leases[i];
        if let Some(error) = lease.pause.as_ref().filter(|e| {
            matches!(
                e.code,
                BrowserErrorCode::Revoked | BrowserErrorCode::TrustChanged
            )
        }) {
            return Ok(Err(refusal(error.clone())));
        }
        if lease.rebound {
            return Ok(Err(BrowserCommandRefusal::StaleDirectoryBinding));
        }
        let Some(row) = lease
            .projection
            .by_id(entry)
            .filter(|r| r.visible && !r.uncertain)
        else {
            return Ok(Err(BrowserCommandRefusal::StaleDirectoryBinding));
        };
        if row.evidence.capability_epoch != lease.traits.epoch {
            return Ok(Err(BrowserCommandRefusal::StaleDirectoryBinding));
        }
        let payment = self
            .scheduler
            .reserve(
                Account::observation(&lease.projection.directory, lease.traits.binding.as_ref()),
                LiveResources {
                    bytes: self
                        .policy
                        .lease_bytes()
                        .map_err(refusal)?
                        .saturating_add(native_bytes(&row.native) as u64 * 4),
                    ..Default::default()
                },
            )
            .map_err(refusal)?;
        let locator = match self
            .driver
            .entry_locator(&lease.projection.directory, &row.native)
        {
            Ok(locator) => locator,
            Err(error) => return Ok(Err(refusal(error))),
        };
        Ok(Ok(EntryWitness {
            view: view.clone(),
            display: entry.clone(),
            directory: lease.projection.directory.clone(),
            binding: lease.traits.binding.clone(),
            native: row.native.clone(),
            evidence: row.evidence.clone(),
            rule_version: self.recognition_rules,
            locator,
            local_directory: lease.local_directory.clone(),
            _payment: payment,
        }))
    }

    pub fn validate_entry(
        &self,
        owner: &NativeOwner,
        entry: &EntryWitness,
    ) -> Result<(), BrowserCommandRefusal> {
        let i = self.lease_index(owner, &entry.view)?;
        let lease = &self.leases[i];
        let row = lease
            .projection
            .by_id(&entry.display)
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        if lease.rebound
            || !row.visible
            || row.uncertain
            || lease.pause.as_ref().is_some_and(|e| {
                matches!(
                    e.code,
                    BrowserErrorCode::Revoked | BrowserErrorCode::TrustChanged
                )
            })
            || lease.projection.directory != entry.directory
            || lease.traits.binding != entry.binding
            || lease.traits.epoch != entry.evidence.capability_epoch
            || lease.local_directory != entry.local_directory
            || row.native != entry.native
            || row.evidence != entry.evidence
            || self.recognition_rules != entry.rule_version
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        Ok(())
    }

    pub fn next_recognition(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<Option<RecognitionWork>, BrowserCommandRefusal> {
        self.recognition_step(owner, view).map(|step| step.work)
    }
    pub fn recognition_step(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
    ) -> Result<RecognitionStep, BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        let lease = &self.leases[i];
        // HDFS D3 authorizes no background source work. Local reads only the
        // existing observed candidates; S3 recognition reads no object bytes.
        let Some(row) = lease.recognition_candidate() else {
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        };
        let id = OperationId(next_id().map_err(refusal)?);
        let account =
            Account::observation(&lease.projection.directory, lease.traits.binding.as_ref());
        // Original observation prepayment covers the bounded result before the
        // recognizer can allocate it, including publication's encoded copies.
        let result_bytes = MAX_BROWSER_CANDIDATES.saturating_mul(512);
        self.fund_lease(i, result_bytes.saturating_mul(16))
            .map_err(refusal)?;
        let descriptors = if lease.traits.endpoint == EndpointKind::LocalVolume {
            if row.native.kind == BrowserEntryKind::Directory {
                (prisena_format_plugin_contract::MAX_RECOGNITION_MARKERS
                    * (prisena_format_plugin_contract::MAX_RECOGNITION_MARKER_DEPTH + 1)
                    + 6) as u32
            } else {
                6
            }
        } else {
            0
        };
        let display = row.wire.display_id.clone();
        self.scheduler
            .enqueue(
                id,
                account,
                BrowserInterest::BackgroundRecognition,
                LiveResources {
                    bytes: self.policy.probes.per_operation.bytes as u64,
                    tasks: 1,
                    permits: 1,
                    file_descriptors: descriptors,
                    ..Default::default()
                },
                self.clock.now(),
            )
            .map_err(refusal)?;
        let payment = self
            .scheduler
            .next_for(self.clock.now(), |candidate| candidate == id)
            .map_err(refusal)?;
        let Some((_, payment)) = payment else {
            self.scheduler.cancel(id);
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        };
        self.recognition_entry_step(owner, view, &display, payment, false)
    }

    /// Both initial and batched candidates obtain their original resources
    /// before the one rate debit. Nothing re-enters next_for after spending
    /// the last token, so that token always reaches work or locator exclusion.
    fn recognition_entry_step(
        &mut self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
        display: &BrowserDisplayId,
        payment: Reservation,
        defer_publication: bool,
    ) -> Result<RecognitionStep, BrowserCommandRefusal> {
        let i = self.lease_index(owner, view)?;
        let lease = &self.leases[i];
        let account =
            Account::observation(&lease.projection.directory, lease.traits.binding.as_ref());
        let prepared = self.prepare_entry_witness(owner, view, display)?;
        if self
            .scheduler
            .admit_rate(
                &account,
                BrowserInterest::BackgroundRecognition,
                false,
                self.clock.now(),
            )
            .is_err()
        {
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        }
        let entry = match prepared {
            Ok(entry) => entry,
            Err(error) => {
                let issue = match error {
                    BrowserCommandRefusal::Unavailable { issue } => issue,
                    _ => issue(failure(BrowserErrorCode::ContinuationInvalid)),
                };
                // The observation/rule update path resets this to Unknown.
                // A permanently unusable locator must not monopolize the head.
                if let Some(row) = self.leases[i]
                    .projection
                    .rows
                    .iter_mut()
                    .find(|r| r.wire.display_id == *display)
                {
                    row.wire.recognition = BrowserRecognition::Unavailable { issue };
                }
                if !defer_publication {
                    self.publish(i).map_err(refusal)?;
                }
                return Ok(RecognitionStep {
                    work: None,
                    progressed: true,
                });
            }
        };
        Ok(RecognitionStep {
            work: Some(RecognitionWork {
                entry,
                _operation: payment,
            }),
            progressed: true,
        })
    }

    pub fn commit_recognition(
        &mut self,
        owner: &NativeOwner,
        work: &RecognitionWork,
        result: BrowserRecognition,
    ) -> Result<(), BrowserCommandRefusal> {
        let i = self.commit_recognition_row(owner, work, result)?;
        self.publish(i).map_err(refusal)
    }

    /// Extend one serial blocking operation with another paid sibling. Every
    /// candidate still debits the existing class rate; only the task/permit
    /// reservation is shared. Keep the same kind so the original descriptor
    /// quote also covers the next candidate's marker work.
    pub fn next_recognition_in_batch(
        &mut self,
        owner: &NativeOwner,
        first: &RecognitionWork,
        completed: &[BrowserDisplayId],
    ) -> Result<RecognitionStep, BrowserCommandRefusal> {
        self.validate_entry(owner, &first.entry)?;
        let i = self.lease_index(owner, &first.entry.view)?;
        let lease = &self.leases[i];
        if lease.traits.endpoint == EndpointKind::Hdfs
            || !lease.receipt_delivered
            || (lease.calibration == BrowserCalibrationMode::ExplicitAndManualOnly
                && lease.interest != BrowserInterest::ForegroundDirect)
        {
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        }
        let Some(row) = lease.projection.rows.iter().find(|r| {
            r.visible
                && !r.uncertain
                && r.native.kind == first.entry.native.kind
                && (r.pinned || lease.recognition_window.contains(&r.wire.display_id))
                && !completed.contains(&r.wire.display_id)
                && matches!(r.wire.recognition, BrowserRecognition::Unknown)
        }) else {
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        };
        let display = row.wire.display_id.clone();
        self.fund_lease(i, MAX_BROWSER_CANDIDATES.saturating_mul(512 * 16))
            .map_err(refusal)?;
        self.recognition_entry_step(
            owner,
            &first.entry.view,
            &display,
            first._operation.clone(),
            true,
        )
    }

    /// Commit each still-current witness, then publish one window target.
    /// Stale rows do not suppress valid siblings or acquire fresh authority.
    pub fn commit_recognition_batch(
        &mut self,
        owner: &NativeOwner,
        mut results: Vec<(RecognitionWork, BrowserRecognition)>,
        excluded: bool,
    ) -> Result<(), BrowserCommandRefusal> {
        if let Some((first, _)) = results.first()
            && results
                .iter()
                .any(|(work, _)| work.entry.view != first.entry.view)
        {
            return Err(BrowserCommandRefusal::InvalidRequest);
        }
        if !excluded
            && results.len() == 1
            && let Some((work, result)) = results.pop()
        {
            return self.commit_recognition(owner, &work, result);
        }
        let mut changed = if excluded {
            results
                .first()
                .and_then(|(work, _)| self.lease_index(owner, &work.entry.view).ok())
        } else {
            None
        };
        for (work, result) in results {
            if let Ok(i) = self.commit_recognition_row(owner, &work, result) {
                changed = Some(i);
            }
        }
        if let Some(i) = changed {
            self.publish(i).map_err(refusal)?;
        }
        Ok(())
    }

    fn commit_recognition_row(
        &mut self,
        owner: &NativeOwner,
        work: &RecognitionWork,
        result: BrowserRecognition,
    ) -> Result<usize, BrowserCommandRefusal> {
        self.validate_entry(owner, &work.entry)?;
        if matches!(
            result,
            BrowserRecognition::Unknown | BrowserRecognition::Checking
        ) || matches!(&result, BrowserRecognition::Candidates { candidates }
                if candidates.is_empty() || candidates.len() > MAX_BROWSER_CANDIDATES || candidates.capacity() > MAX_BROWSER_CANDIDATES
                    || candidates.iter().any(|c| c.format_id.capacity() > 128 || !prisena_format_plugin_contract::valid_format_identifier(&c.format_id)))
        {
            return Err(BrowserCommandRefusal::InvalidRequest);
        }
        encoded_size(&result, MAX_BROWSER_CANDIDATES * 512).map_err(refusal)?;
        let i = self.lease_index(owner, &work.entry.view)?;
        self.fund_lease(i, MAX_BROWSER_CANDIDATES * 512 * 16)
            .map_err(refusal)?;
        let row = self.leases[i]
            .projection
            .rows
            .iter_mut()
            .find(|r| r.wire.display_id == work.entry.display)
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        row.wire.recognition = result;
        Ok(i)
    }
}
