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
    marker_fds: u32,
}

impl RecognitionWork {
    pub fn parent_owner(&self, descriptors: u32, bytes: u64) -> Option<Arc<dyn Send + Sync>> {
        let quote = self._operation.resources();
        let markers = if self.entry.native.kind == BrowserEntryKind::Directory {
            self.marker_fds
        } else {
            0
        };
        // Structural peak besides retained ancestry: the held candidate and
        // two temporary Root-validation FDs. Preserve the marker allowance.
        // Cache FDs use this original payment, never another reserve call.
        if descriptors.saturating_add(markers).saturating_add(3) > quote.file_descriptors
            || bytes > quote.bytes
        {
            return None;
        }
        Some(Arc::new(self._operation.clone()))
    }

    pub fn retained_owner(&self) -> Arc<dyn Send + Sync> {
        Arc::new(self._operation.clone())
    }
}

pub(crate) struct RecognitionStep {
    pub work: Option<RecognitionWork>,
    pub progressed: bool,
}

impl<D: NamespaceDriver> Lease<D> {
    fn recognition_candidate(&self) -> Option<&super::super::projection::Resident> {
        if self.traits.endpoint == EndpointKind::Hdfs
            || !self.recognition_pending
            || self.released
            || self.rebound
            || !self.receipt_delivered
            || (self.calibration == BrowserCalibrationMode::ExplicitAndManualOnly
                && self.interest != BrowserInterest::ForegroundDirect)
        {
            return None;
        }
        let eligible = |r: &&super::super::projection::Resident| {
            matches!(r.wire.recognition, BrowserRecognition::Unknown) && r.visible && !r.uncertain
        };
        if self.recognition_slots_valid {
            self.recognition_rows().find(eligible)
        } else {
            #[cfg(test)]
            self.recognition_fallback_scans
                .set(self.recognition_fallback_scans.get() + 1);
            self.recognition_window
                .iter()
                .filter_map(|id| self.projection.by_id(id))
                .chain(self.projection.rows.iter().filter(|row| row.pinned))
                .find(eligible)
        }
    }

    fn recognition_rows(&self) -> impl Iterator<Item = &super::super::projection::Resident> {
        self.recognition_slots.iter().filter_map(|(id, index)| {
            self.projection
                .rows
                .get(*index)
                .filter(|row| row.wire.display_id == *id)
        })
    }

    fn recognition_row(
        &self,
        id: &BrowserDisplayId,
    ) -> Option<&super::super::projection::Resident> {
        let (_, index) = self
            .recognition_slots
            .iter()
            .find(|(candidate, _)| candidate == id)?;
        self.projection
            .rows
            .get(*index)
            .filter(|row| row.wire.display_id == *id)
    }
}

impl<D: NamespaceDriver + 'static> StorageBrowser<D> {
    pub fn set_recognition_marker_fds(&mut self, descriptors: u32) -> Result<(), BrowserFailure> {
        let bound = (prisena_format_plugin_contract::MAX_RECOGNITION_MARKERS
            * prisena_format_plugin_contract::MAX_RECOGNITION_MARKER_DEPTH)
            as u32;
        if descriptors > bound {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.recognition_marker_fds = descriptors;
        Ok(())
    }
    fn prepare_recognition_slots(&mut self, i: usize) -> Result<(), BrowserCommandRefusal> {
        let lease = &self.leases[i];
        if lease.recognition_slots_valid {
            return Ok(());
        }
        let (pins, pin_quote) = lease.projection.rows.iter().filter(|row| row.pinned).fold(
            (0usize, 0usize),
            |(count, bytes), row| {
                (
                    count + 1,
                    bytes.saturating_add(
                        std::mem::size_of::<(BrowserDisplayId, usize)>()
                            + row.wire.display_id.0.capacity(),
                    ),
                )
            },
        );
        let window_quote = lease
            .recognition_window
            .iter()
            .map(|id| std::mem::size_of::<(BrowserDisplayId, usize)>() + id.0.capacity())
            .sum::<usize>();
        self.fund_lease(i, window_quote.saturating_add(pin_quote).saturating_mul(16))
            .map_err(refusal)?;
        let lease = &mut self.leases[i];
        #[cfg(test)]
        {
            self.test_recognition_cache_rows += 2 * lease.projection.rows.len();
        }
        let slots: std::collections::HashMap<_, _> = lease
            .recognition_window
            .iter()
            .enumerate()
            .map(|(slot, id)| (id.0.as_str(), slot))
            .collect();
        let mut prepared = Vec::with_capacity(lease.recognition_window.len() + pins);
        prepared.extend(
            lease
                .recognition_window
                .iter()
                .map(|id| (id.clone(), usize::MAX)),
        );
        for (index, row) in lease.projection.rows.iter().enumerate() {
            if let Some(slot) = slots.get(row.wire.display_id.0.as_str()) {
                if let Some((_, position)) = prepared.get_mut(*slot) {
                    *position = index;
                }
            } else if row.pinned {
                prepared.push((row.wire.display_id.clone(), index));
            }
        }
        lease.recognition_slots = prepared;
        lease.recognition_slots_valid = true;
        Ok(())
    }
    #[cfg(test)]
    pub fn test_recognition_cache_work(&self) -> usize {
        self.test_recognition_cache_rows
    }
    #[cfg(test)]
    pub fn test_recognition_fallback_scans(&self) -> usize {
        self.leases
            .iter()
            .map(|lease| lease.recognition_fallback_scans.get())
            .sum()
    }
    #[cfg(test)]
    pub fn test_bad_recognition_locator(&mut self, display: BrowserDisplayId) {
        self.test_bad_locator = Some(display);
    }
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
        self.prepare_entry_witness(owner, view, entry, false)?
    }

    /// Outer errors refuse lease resolution or resource acquisition; inner
    /// errors preserve deterministic exclusion of unusable witnesses/locators.
    fn prepare_entry_witness(
        &self,
        owner: &NativeOwner,
        view: &BrowserViewRef,
        entry: &BrowserDisplayId,
        in_window: bool,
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
        let Some(row) = (if in_window {
            lease.recognition_row(entry)
        } else {
            lease.projection.by_id(entry)
        })
        .filter(|r| r.visible && !r.uncertain) else {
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
        #[cfg(test)]
        if self.test_bad_locator.as_ref() == Some(entry) {
            return Ok(Err(refusal(failure(BrowserErrorCode::UnsupportedPath))));
        }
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
        let i = self.validate_recognition_scope(owner, entry)?;
        let lease = &self.leases[i];
        let row = lease
            .projection
            .by_id(&entry.display)
            .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
        if !row.visible
            || row.uncertain
            || row.native != entry.native
            || row.evidence != entry.evidence
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        Ok(())
    }

    fn validate_recognition_scope(
        &self,
        owner: &NativeOwner,
        entry: &EntryWitness,
    ) -> Result<usize, BrowserCommandRefusal> {
        let i = self.lease_index(owner, &entry.view)?;
        let lease = &self.leases[i];
        if lease.rebound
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
            || self.recognition_rules != entry.rule_version
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        Ok(i)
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
        if self.leases[i].recognition_candidate().is_none() {
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        }
        self.prepare_recognition_slots(i)?;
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
                self.recognition_marker_fds + super::super::policy::local::RECOGNITION_FDS
            } else {
                super::super::policy::local::RECOGNITION_FDS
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
        let prepared = self.prepare_entry_witness(owner, view, display, true)?;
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
                // Exclusion is effective in the engine immediately. During
                // a batch it joins the final publication; abort/panic can leave
                // it pending until a later publication (which may also be unrelated).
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
        #[cfg(test)]
        self.scheduler
            .track_recognition_witness(&account, &entry._payment);
        Ok(RecognitionStep {
            work: Some(RecognitionWork {
                entry,
                _operation: payment,
                marker_fds: self.recognition_marker_fds,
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
        let i = self.validate_recognition_scope(owner, &first.entry)?;
        if first.marker_fds != self.recognition_marker_fds {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        self.prepare_recognition_slots(i)?;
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
        let Some(row) = lease.recognition_rows().find(|r| {
            matches!(r.wire.recognition, BrowserRecognition::Unknown)
                && r.visible
                && !r.uncertain
                && r.native.kind == first.entry.native.kind
                && !completed.contains(&r.wire.display_id)
        }) else {
            return Ok(RecognitionStep {
                work: None,
                progressed: false,
            });
        };
        let display = row.wire.display_id.clone();
        // The first admission already paid the result envelope and original
        // operation. Witnesses pay their own bytes; publication funds copies.
        // Do not rescan the resident projection for funding on every sibling.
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
