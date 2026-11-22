use core::fmt;

use krb5::stock::{CheckedTime, Failure as ProviderFailure, NameNodeGssContext};
use krb5::token::{ContextKey, HEADER_LEN, PerMessageTokens};
use prisena_hdfs_contract::MinimumProtectionV2;
use zeroize::Zeroizing;

use crate::NameNodeProtection;
use crate::proto::{Budget, Message};

const MAX_SEND_PLAINTEXT: usize = 16 * 1024;
const MAX_RECEIVE_PLAINTEXT: usize = 1024 * 1024;
const MAX_CONTROL_TOKEN: usize = 64 * 1024;

impl NameNodeProtection {
    pub fn satisfies(self, minimum: MinimumProtectionV2) -> bool {
        let threshold = match minimum {
            MinimumProtectionV2::FollowCluster => Self::Authentication,
            MinimumProtectionV2::IntegrityRequired => Self::Integrity,
            MinimumProtectionV2::PrivacyRequired => Self::Privacy,
        };
        self >= threshold
    }
}

/// Record bounds for a negotiated integrity or privacy layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecordLimits {
    pub send_plaintext: usize,
    pub receive_token: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SaslFailure {
    CredentialExpired,
    ProtectionInsufficient(NameNodeProtection),
    RecordLimit,
    Protocol,
    Closed,
}

impl fmt::Display for SaslFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::CredentialExpired => "HDFS NameNode Kerberos credentials expired",
            Self::ProtectionInsufficient(_) => {
                "HDFS NameNode offered protection below the required minimum"
            }
            Self::RecordLimit => "HDFS NameNode SASL token exceeds its negotiated bound",
            Self::Protocol => "HDFS NameNode SASL validation failed",
            Self::Closed => "HDFS NameNode SASL layer is closed",
        })
    }
}

impl core::error::Error for SaslFailure {}

struct ProtectionLayer {
    context: NameNodeGssContext,
    send_sequence: u64,
    receive_sequence: u64,
    protection: NameNodeProtection,
    limits: Option<RecordLimits>,
    overhead: usize,
}

/// The authenticated selection, awaiting the NameNode's outer SASL SUCCESS.
pub struct LayerSelection(ProtectionLayer);

impl LayerSelection {
    pub(super) fn protection(&self) -> NameNodeProtection {
        self.0.protection
    }

    pub fn confirm(self, message: &[u8], now: CheckedTime) -> Result<SaslLayer, SaslFailure> {
        validate_success(message)?;
        live_tokens(&self.0.context, now)?;
        Ok(SaslLayer {
            active: Some(self.0),
        })
    }
}

pub(super) fn validate_success(message: &[u8]) -> Result<(), SaslFailure> {
    if message.len() > MAX_CONTROL_TOKEN {
        return Err(SaslFailure::RecordLimit);
    }
    let fields = Message(message);
    fields
        .verify(&[1, 2, 3], &[], false, &mut Budget::default())
        .map_err(|_| SaslFailure::Protocol)?;
    let version = fields.uint(1).map_err(|_| SaslFailure::Protocol)?;
    let state = fields.need_uint(2).map_err(|_| SaslFailure::Protocol)?;
    let token = fields.bytes(3).map_err(|_| SaslFailure::Protocol)?;
    if version.is_some_and(|value| value != 0)
        || state != 0
        || token.is_some_and(|bytes| !bytes.is_empty())
    {
        return Err(SaslFailure::Protocol);
    }
    Ok(())
}

/// Check the integrity-protected RFC 4752 offer and return the strongest
/// admitted selection plus its integrity-protected response token.
pub fn select_layer(
    context: NameNodeGssContext,
    offer: &[u8],
    minimum: MinimumProtectionV2,
    now: CheckedTime,
) -> Result<(LayerSelection, Vec<u8>), SaslFailure> {
    let tokens = live_tokens(&context, now)?;
    let enctype = tokens.crypto().enctype();
    let integrity_overhead = HEADER_LEN + enctype.checksum_len();
    let privacy_overhead = 2 * HEADER_LEN + enctype.overhead();
    let control_len = integrity_overhead + 4;
    if offer.len() != control_len {
        return Err(SaslFailure::RecordLimit);
    }
    let verified = tokens
        .verify_wrap_unsealed(offer)
        .map_err(|_| SaslFailure::Protocol)?;
    if verified.seq != context.receive_sequence() {
        return Err(SaslFailure::Protocol);
    }
    let offer: [u8; 4] = verified
        .message
        .try_into()
        .map_err(|_| SaslFailure::Protocol)?;
    let (protection, limits, overhead) =
        choose_layer(offer, minimum, integrity_overhead, privacy_overhead)?;
    let local_max = limits
        .map_or(0, |limits| limits.receive_token as u32)
        .to_be_bytes();
    let response = [protection as u8, local_max[1], local_max[2], local_max[3]];
    let send = context.send_sequence();
    let receive = context.receive_sequence();
    let selection = tokens
        .emit_wrap_unsealed(send, &response, 0)
        .map_err(|_| SaslFailure::Protocol)?;
    if selection.len() != control_len {
        return Err(SaslFailure::RecordLimit);
    }
    Ok((
        LayerSelection(ProtectionLayer {
            context,
            send_sequence: send.checked_add(1).ok_or(SaslFailure::Protocol)?,
            receive_sequence: receive.checked_add(1).ok_or(SaslFailure::Protocol)?,
            protection,
            limits,
            overhead,
        }),
        selection,
    ))
}

fn choose_layer(
    offer: [u8; 4],
    minimum: MinimumProtectionV2,
    integrity_overhead: usize,
    privacy_overhead: usize,
) -> Result<(NameNodeProtection, Option<RecordLimits>, usize), SaslFailure> {
    let (protection, overhead) = if offer[0] & NameNodeProtection::Privacy as u8 != 0 {
        (NameNodeProtection::Privacy, privacy_overhead)
    } else if offer[0] & NameNodeProtection::Integrity as u8 != 0 {
        (NameNodeProtection::Integrity, integrity_overhead)
    } else if offer[0] & NameNodeProtection::Authentication as u8 != 0 {
        (NameNodeProtection::Authentication, 0)
    } else {
        return Err(SaslFailure::Protocol);
    };
    if !protection.satisfies(minimum) {
        return Err(SaslFailure::ProtectionInsufficient(protection));
    }
    if protection == NameNodeProtection::Authentication {
        // Stock OpenJDK also sends its default receive size in auth-only
        // offers. There is no application security layer to use that value.
        return Ok((protection, None, overhead));
    }
    let peer_max = u32::from_be_bytes([0, offer[1], offer[2], offer[3]]) as usize;
    let send_plaintext = peer_max
        .checked_sub(overhead)
        .filter(|&size| size > 0)
        .ok_or(SaslFailure::RecordLimit)?
        .min(MAX_SEND_PLAINTEXT);
    let limits = RecordLimits {
        send_plaintext,
        receive_token: MAX_RECEIVE_PLAINTEXT + overhead,
    };
    Ok((protection, Some(limits), overhead))
}

/// A completed NameNode SASL exchange. Record failures retire the layer.
pub struct SaslLayer {
    active: Option<ProtectionLayer>,
}

impl SaslLayer {
    pub fn protection(&self) -> Result<NameNodeProtection, SaslFailure> {
        Ok(self.active.as_ref().ok_or(SaslFailure::Closed)?.protection)
    }

    pub fn limits(&self) -> Result<Option<RecordLimits>, SaslFailure> {
        Ok(self.active.as_ref().ok_or(SaslFailure::Closed)?.limits)
    }

    pub fn checkpoint(&mut self, now: CheckedTime) -> Result<(), SaslFailure> {
        let active = self.active.take().ok_or(SaslFailure::Closed)?;
        live_tokens(&active.context, now)?;
        self.active = Some(active);
        Ok(())
    }

    pub fn wrap(&mut self, plaintext: &[u8], now: CheckedTime) -> Result<Vec<u8>, SaslFailure> {
        let mut active = self.active.take().ok_or(SaslFailure::Closed)?;
        let tokens = live_tokens(&active.context, now)?;
        let limits = active.limits.ok_or(SaslFailure::Protocol)?;
        if plaintext.is_empty() || plaintext.len() > limits.send_plaintext {
            return Err(SaslFailure::RecordLimit);
        }
        let token = match active.protection {
            NameNodeProtection::Authentication => return Err(SaslFailure::Protocol),
            NameNodeProtection::Integrity => {
                tokens.emit_wrap_unsealed(active.send_sequence, plaintext, 0)
            }
            NameNodeProtection::Privacy => tokens.emit_wrap(active.send_sequence, plaintext),
        }
        .map_err(|_| SaslFailure::Protocol)?;
        if token.len() != plaintext.len() + active.overhead {
            return Err(SaslFailure::RecordLimit);
        }
        active.send_sequence = active
            .send_sequence
            .checked_add(1)
            .ok_or(SaslFailure::Protocol)?;
        self.active = Some(active);
        Ok(token)
    }

    pub fn unwrap(
        &mut self,
        token: &[u8],
        now: CheckedTime,
    ) -> Result<Zeroizing<Vec<u8>>, SaslFailure> {
        let mut active = self.active.take().ok_or(SaslFailure::Closed)?;
        let tokens = live_tokens(&active.context, now)?;
        let limits = active.limits.ok_or(SaslFailure::Protocol)?;
        if token.len() <= active.overhead || token.len() > limits.receive_token {
            return Err(SaslFailure::RecordLimit);
        }
        let verified = match active.protection {
            NameNodeProtection::Authentication => return Err(SaslFailure::Protocol),
            NameNodeProtection::Integrity => tokens.verify_wrap_unsealed(token),
            NameNodeProtection::Privacy => tokens.unwrap(token),
        }
        .map_err(|_| SaslFailure::Protocol)?;
        let message = Zeroizing::new(verified.message);
        if verified.seq != active.receive_sequence {
            return Err(SaslFailure::Protocol);
        }
        if message.is_empty() || message.len() > MAX_RECEIVE_PLAINTEXT {
            return Err(SaslFailure::RecordLimit);
        }
        active.receive_sequence = active
            .receive_sequence
            .checked_add(1)
            .ok_or(SaslFailure::Protocol)?;
        self.active = Some(active);
        Ok(message)
    }
}

fn live_tokens(
    context: &NameNodeGssContext,
    now: CheckedTime,
) -> Result<&PerMessageTokens<ContextKey>, SaslFailure> {
    context.tokens_at(now).map_err(|error| match error {
        ProviderFailure::Clock => SaslFailure::CredentialExpired,
        _ => SaslFailure::Protocol,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_strongest_compatible_offer_and_actual_token_overhead() {
        let follow = MinimumProtectionV2::FollowCluster;
        assert_eq!(
            choose_layer([1, 0, 0, 0], follow, 28, 60),
            Ok((NameNodeProtection::Authentication, None, 0))
        );
        assert_eq!(
            choose_layer([1, 1, 0, 0], follow, 28, 60),
            Ok((NameNodeProtection::Authentication, None, 0))
        );
        assert_eq!(
            choose_layer([3, 0, 1, 0], follow, 28, 60),
            Ok((
                NameNodeProtection::Integrity,
                Some(RecordLimits {
                    send_plaintext: 256 - 28,
                    receive_token: 1024 * 1024 + 28
                }),
                28,
            ))
        );
        assert_eq!(
            choose_layer([0x87, 1, 0, 0], follow, 28, 60),
            Ok((
                NameNodeProtection::Privacy,
                Some(RecordLimits {
                    send_plaintext: 16 * 1024,
                    receive_token: 1024 * 1024 + 60
                }),
                60,
            ))
        );
    }

    #[test]
    fn refuses_an_inadequate_offer_and_never_weakens_the_strongest_layer() {
        assert_eq!(
            choose_layer([1, 0, 0, 0], MinimumProtectionV2::IntegrityRequired, 28, 60),
            Err(SaslFailure::ProtectionInsufficient(
                NameNodeProtection::Authentication
            ))
        );
        assert_eq!(
            choose_layer([3, 0, 1, 0], MinimumProtectionV2::PrivacyRequired, 28, 60),
            Err(SaslFailure::ProtectionInsufficient(
                NameNodeProtection::Integrity
            ))
        );
        assert_eq!(
            choose_layer([7, 0, 0, 60], MinimumProtectionV2::FollowCluster, 28, 60),
            Err(SaslFailure::RecordLimit)
        );
        assert_eq!(
            choose_layer([0x80, 0, 0, 1], MinimumProtectionV2::FollowCluster, 28, 60),
            Err(SaslFailure::Protocol)
        );
    }
}
