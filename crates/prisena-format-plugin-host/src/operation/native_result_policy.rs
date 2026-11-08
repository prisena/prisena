use prisena_format_plugin_contract::WorkerCallPolicyV1;
use std::alloc::Layout;
const SCHEMA: &str = "c6970578b842178a123c3789e294653847425a7f00f80fcb4e20957ca8a8fd59";
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeSelectedCallPolicy {
    revision: u64,
    policy: WorkerCallPolicyV1,
}
impl NativeSelectedCallPolicy {
    pub(super) fn from_actual_acknowledged_source(
        revision: u64,
        policy: WorkerCallPolicyV1,
    ) -> Self {
        Self { revision, policy }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn schema_sha256(&self) -> &'static str {
        SCHEMA
    }
    pub fn control_timeout_seconds(&self) -> u64 {
        self.policy.control_timeout_seconds
    }
    pub fn transfer_timeout_seconds(&self) -> u64 {
        self.policy.transfer_timeout_seconds
    }
    pub fn constructor_requested_layouts_for_loan<
        L: super::retained_current::NativeRetainedCurrentLoan,
    >(
        &self,
    ) -> [Layout; 7] {
        let base = self.constructor_requested_layouts();
        [
            base[0],
            base[1],
            base[2],
            base[3],
            base[4],
            base[5],
            Layout::new::<NativeOwnedCallPolicy<L>>(),
        ]
    }
    /// Caller already issued genuine SAME source loan covering this exact
    /// constructor quote. This data descriptor never mints an original/payer.
    pub fn construct_with_loan<L: super::retained_current::NativeRetainedCurrentLoan>(
        self,
        loan: L,
    ) -> NativeOwnedCallPolicy<L> {
        use prisena_format_plugin_contract::grpc_wire::{
            CallPolicySnapshot, PolicyValue, policy_value,
        };
        use std::fmt::Write as _;
        fn text(s: &str) -> String {
            let mut value = String::with_capacity(s.len());
            value.push_str(s);
            value
        }
        // Allocate the paid backing before child Strings; preserve the
        // selected construction order without an extra array value.
        fn preallocated_values() -> Vec<PolicyValue> {
            Vec::with_capacity(2)
        }
        let mut guarded = NativeOwnedCallPolicy {
            policy: None,
            loan: std::mem::ManuallyDrop::new(Some(loan)),
        };
        let mut revision = String::with_capacity(self.constructor_requested_layouts()[0].size());
        let _ = write!(&mut revision, "settings-{}", self.revision);
        let mut values = preallocated_values();
        values.push(PolicyValue {
            key: Some(text("controlTimeoutSeconds")),
            value: Some(policy_value::Value::UnsignedInteger(
                self.policy.control_timeout_seconds,
            )),
        });
        values.push(PolicyValue {
            key: Some(text("transferTimeoutSeconds")),
            value: Some(policy_value::Value::UnsignedInteger(
                self.policy.transfer_timeout_seconds,
            )),
        });
        guarded.policy = Some(CallPolicySnapshot {
            settings_revision: Some(revision),
            policy_schema_sha256: Some(text(SCHEMA)),
            values,
        });
        guarded
    }
    pub fn constructor_requested_layouts(&self) -> [Layout; 6] {
        use prisena_format_plugin_contract::grpc_wire::{CallPolicySnapshot, PolicyValue};
        let mut n = self.revision;
        let mut digits = 1;
        while n >= 10 {
            digits += 1;
            n /= 10;
        }
        [
            Layout::array::<u8>(9 + digits).expect("actualrevision"),
            Layout::array::<u8>(SCHEMA.len()).expect("sourceSchema"),
            Layout::array::<PolicyValue>(2).expect("actualfixed2policies"),
            Layout::array::<u8>("controlTimeoutSeconds".len()).expect("actualkey"),
            Layout::array::<u8>("transferTimeoutSeconds".len()).expect("actualkey"),
            Layout::new::<CallPolicySnapshot>(),
        ]
    }
}

/// Actual selected source policy and prior caller invoice. No Default/serde/
/// Value/payer getter. Only process-owned real current can issue the loan.
pub struct NativeOwnedCallPolicy<L: super::retained_current::NativeRetainedCurrentLoan> {
    policy: Option<prisena_format_plugin_contract::grpc_wire::CallPolicySnapshot>,
    loan: std::mem::ManuallyDrop<Option<L>>,
}
impl<L: super::retained_current::NativeRetainedCurrentLoan> NativeOwnedCallPolicy<L> {
    pub fn into_parts(
        mut self,
    ) -> (
        prisena_format_plugin_contract::grpc_wire::CallPolicySnapshot,
        L,
    ) {
        let policy = self.policy.take().expect("actual paid selected policy");
        let loan =
            unsafe { std::mem::ManuallyDrop::take(&mut self.loan) }.expect("original source loan");
        self.loan = std::mem::ManuallyDrop::new(None);
        (policy, loan)
    }
}
impl<L: super::retained_current::NativeRetainedCurrentLoan> Drop for NativeOwnedCallPolicy<L> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(loan) = self.loan.as_ref() {
                loan.poison_original();
            }
            std::mem::forget(self.policy.take());
            return;
        }
        drop(self.policy.take());
        drop(unsafe { std::mem::ManuallyDrop::take(&mut self.loan) });
        self.loan = std::mem::ManuallyDrop::new(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_selected_policy_source_matches_actual_managed_schema_and_real2producer() {
        assert_eq!(
            SCHEMA,
            prisena_format_plugin_contract::worker_job_policy_schema_sha256_v1().0
        );
        assert_eq!(
            prisena_format_plugin_contract::encode_worker_call_policy_v1(WorkerCallPolicyV1 {
                control_timeout_seconds: 1,
                transfer_timeout_seconds: 2
            })
            .len(),
            2
        );
    }
}
