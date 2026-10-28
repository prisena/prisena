# Checked service-only SASL mechanism candidate

This excluded module preserves the normal RFC4752 mechanism's finite phases,
strict direction/sequence checks, confidentiality selection and bounded records,
but accepts only the controlled provider's `CheckedServiceCredential` and
`InitiatorContext::new_checked` entry. It does not acquire credentials or open a
socket. The [checked Host client](../checked-host/README.md) supplies explicit
identity authority, caller time and independent payments through all dependent
context/token owners; arbitrary callers gain no such payment automatically.

[The normal Docker record](../checked-host/VERIFICATION.md) binds its actual
runtime result. Requested flags remain labelled requested. No application source,
Reader, macOS acceptance or whole-process erasure claim is made.
