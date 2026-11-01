//! Check transport seam: production only establishes and closes a protected NN.
use super::{AuthorityControl, ledger};
use krb5::checked::CheckedServiceCredential;
use prisena_hdfs_nn::{CheckProof, CloseReport, NameNodeBinding};

pub(super) trait NameNodeCheck: Sync {
    fn check<'a>(
        &'a self,
        binding: NameNodeBinding<'a>,
        credential: &'a CheckedServiceCredential,
        control: &'a AuthorityControl,
        funding: &'a ledger::NnFunding,
    ) -> impl std::future::Future<Output = prisena_hdfs_nn::Result<(CheckProof, CloseReport)>> + Send + 'a;
}
pub(super) struct NativeNameNode;
impl NameNodeCheck for NativeNameNode {
    async fn check(
        &self,
        binding: NameNodeBinding<'_>,
        credential: &CheckedServiceCredential,
        control: &AuthorityControl,
        funding: &ledger::NnFunding,
    ) -> prisena_hdfs_nn::Result<(CheckProof, CloseReport)> {
        let mut client = prisena_hdfs_nn::NnClient::connect(
            binding,
            None,
            credential,
            control,
            funding,
            prisena_hdfs_nn::Limits {
                deadline: control.deadline,
                connection: funding.allowance(),
                traversal_entries: prisena_hdfs_nn::TraversalEntryCeilings {
                    max_inspected_entries: 0,
                    max_directory_entries: 0,
                },
            },
        )
        .await?;
        let proof = client.check_proof()?;
        Ok((proof, client.close()))
    }
}
