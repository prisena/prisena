use super::*;

struct Entry<'a> {
    components: &'a [&'a str],
    realm: &'a str,
    name_type: u32,
    kvno: u32,
    enctype: u16,
    key_bytes: usize,
}

impl Entry<'_> {
    fn append(&self, table: &mut Vec<u8>) {
        let mut record = Vec::new();
        record.extend(u16::try_from(self.components.len()).unwrap().to_be_bytes());
        for part in std::iter::once(self.realm).chain(self.components.iter().copied()) {
            record.extend(u16::try_from(part.len()).unwrap().to_be_bytes());
            record.extend(part.as_bytes());
        }
        record.extend(self.name_type.to_be_bytes());
        record.extend(0u32.to_be_bytes());
        record.push(0);
        record.extend(self.enctype.to_be_bytes());
        record.extend(u16::try_from(self.key_bytes).unwrap().to_be_bytes());
        record.extend(std::iter::repeat_n(0xaa, self.key_bytes));
        record.extend(self.kvno.to_be_bytes());
        table.extend(i32::try_from(record.len()).unwrap().to_be_bytes());
        table.extend(record);
    }
}

fn entry(enctype: u16, key_bytes: usize) -> Entry<'static> {
    Entry {
        components: &["read/student", "campus@east"],
        realm: "EXAMPLE.TEST",
        name_type: 1,
        kvno: 512,
        enctype,
        key_bytes,
    }
}

fn configured_client() -> Principal {
    Principal::from_parts(&["read/student", "campus@east"], "EXAMPLE.TEST").unwrap()
}

fn keytab(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut bytes = vec![5, 2];
    for entry in entries {
        entry.append(&mut bytes);
    }
    bytes
}

#[test]
fn admits_all_four_aes_key_shapes_at_the_extended_kvno() {
    let client = configured_client();
    for (enctype, length) in [(17, 16), (18, 32), (19, 16), (20, 32)] {
        let bytes = keytab(&[entry(enctype, length)]);
        assert_eq!(
            confirm_keytab(&client, &bytes),
            Ok(KeyConfirmation {
                raw_bytes: bytes.len(),
                inventory_entries: 1,
                current_kvno: 512,
                selected_ordinal: 0,
                enctype: i32::from(enctype),
                key_bytes: length,
            })
        );
        assert!(krb5::Key::new(i32::from(enctype), vec![0xaa; length]).is_ok());
        assert_eq!(
            confirm_keytab(&client, &keytab(&[entry(enctype, length - 1)])),
            Err(AuthFailure::CurrentKeyShape)
        );
        assert!(krb5::Key::new(i32::from(enctype), vec![0xaa; length - 1]).is_err());
    }
}

#[test]
fn selects_only_the_current_nonzero_version_of_the_exact_client() {
    let client = configured_client();
    let older = Entry {
        kvno: 511,
        ..entry(20, 32)
    };
    let unrelated = Entry {
        realm: "EXAMPLE.test",
        kvno: 513,
        ..entry(20, 32)
    };
    let result = confirm_keytab(&client, &keytab(&[older, unrelated, entry(17, 16)])).unwrap();
    assert_eq!(
        (result.current_kvno, result.enctype, result.selected_ordinal),
        (512, 17, 2)
    );

    let unsupported = Entry {
        kvno: 513,
        ..entry(23, 16)
    };
    assert_eq!(
        confirm_keytab(&client, &keytab(&[entry(18, 32), unsupported])),
        Err(AuthFailure::CurrentKeyMissing)
    );
    let zero_version = Entry {
        kvno: 0,
        ..entry(20, 32)
    };
    assert_eq!(
        confirm_keytab(&client, &keytab(&[zero_version])),
        Err(AuthFailure::CurrentVersionMissing)
    );
}

#[test]
fn validates_every_current_aes_entry_and_uses_a_fixed_order() {
    let client = configured_client();
    let result = confirm_keytab(
        &client,
        &keytab(&[entry(17, 16), entry(18, 32), entry(20, 32), entry(19, 16)]),
    )
    .unwrap();
    assert_eq!(
        (
            result.enctype,
            result.selected_ordinal,
            result.inventory_entries
        ),
        (20, 2, 4)
    );
    assert_eq!(
        confirm_keytab(
            &client,
            &keytab(&[entry(17, 16), entry(20, 32), entry(17, 16)])
        ),
        Err(AuthFailure::CurrentKeyAmbiguous)
    );
    assert_eq!(
        confirm_keytab(&client, &keytab(&[entry(20, 32), entry(19, 32)])),
        Err(AuthFailure::CurrentKeyShape)
    );
}

#[test]
fn compares_structured_client_identity_and_requires_the_ordinary_name_type() {
    let client = configured_client();
    let split = Entry {
        components: &["read", "student", "campus@east"],
        ..entry(20, 32)
    };
    assert_eq!(
        confirm_keytab(&client, &keytab(&[split])),
        Err(AuthFailure::ClientMissing)
    );
    let service_type = Entry {
        name_type: 2,
        ..entry(20, 32)
    };
    assert_eq!(
        confirm_keytab(&client, &keytab(&[entry(20, 32), service_type])),
        Err(AuthFailure::ClientNameType)
    );
    let tgt = Principal::new("krbtgt/EXAMPLE.TEST@EXAMPLE.TEST").unwrap();
    assert_eq!(
        confirm_keytab(&tgt, &keytab(&[entry(20, 32)])),
        Err(AuthFailure::IdentityShape)
    );
}

#[test]
fn refuses_partial_and_unbounded_input_even_after_a_valid_entry() {
    let client = configured_client();
    let mut bytes = keytab(&[entry(20, 32)]);
    let foreign = Entry {
        realm: "FOREIGN.TEST",
        ..entry(17, 16)
    };
    foreign.append(&mut bytes);
    bytes.pop();
    assert_eq!(
        confirm_keytab(&client, &bytes),
        Err(AuthFailure::KeytabFormat)
    );

    let mut bytes = keytab(&[entry(20, 32)]);
    bytes.resize(keytab::MAX_RAW_KEYTAB_BYTES + 1, 0);
    assert_eq!(
        confirm_keytab(&client, &bytes),
        Err(AuthFailure::KeytabFormat)
    );

    let mut bytes = keytab(&[entry(20, 32)]);
    for _ in 0..keytab::MAX_LIVE_ENTRIES {
        foreign.append(&mut bytes);
    }
    assert_eq!(
        confirm_keytab(&client, &bytes),
        Err(AuthFailure::KeytabFormat)
    );

    let mut bytes = keytab(&[entry(20, 32)]);
    for _ in 0..keytab::MAX_RECORD_HEADERS {
        bytes.extend((-1i32).to_be_bytes());
        bytes.push(0);
    }
    assert_eq!(
        confirm_keytab(&client, &bytes),
        Err(AuthFailure::KeytabFormat)
    );
}

#[test]
fn vault_payload_keeps_the_archived_pshk_layout_and_exact_client() {
    use zeroize::Zeroizing;

    let client = configured_client();
    let raw = keytab(&[entry(19, 16)]);
    let credential = NativeHdfsCredential::new(&client, Zeroizing::new(raw.clone())).unwrap();
    assert_eq!(credential.client(), &client);
    let payload = credential.into_vault_payload().unwrap();
    let spelling = client.as_str().as_bytes();
    let expected = [
        &b"PSHK\x01"[..],
        &(spelling.len() as u32).to_be_bytes(),
        &(raw.len() as u32).to_be_bytes(),
        spelling,
        &raw,
    ]
    .concat();
    assert_eq!(payload.as_slice(), expected);
    let view = borrow_vault_keytab(&client, &payload).unwrap();
    assert_eq!(view.keytab(), raw);
    assert_eq!(view.confirmation(), confirm_keytab(&client, &raw).unwrap());

    let different =
        Principal::from_parts(&["read/student", "campus@east"], "EXAMPLE.test").unwrap();
    assert_eq!(
        borrow_vault_keytab(&different, &payload).err(),
        Some(HdfsCredentialError::ClientMismatch)
    );
}

#[test]
fn vault_envelope_refuses_wrong_version_trailing_bytes_and_invalid_keytab() {
    use zeroize::Zeroizing;

    let client = configured_client();
    let original = NativeHdfsCredential::new(&client, Zeroizing::new(keytab(&[entry(18, 32)])))
        .unwrap()
        .into_vault_payload()
        .unwrap();
    let mut other_version = original.clone();
    other_version[4] = 2;
    let mut trailing = original.clone();
    trailing.push(0);
    let mut declared = original.clone();
    declared[9..13].copy_from_slice(&u32::MAX.to_be_bytes());
    for invalid in [other_version, trailing, declared] {
        assert_eq!(
            borrow_vault_keytab(&client, &invalid).err(),
            Some(HdfsCredentialError::InvalidEnvelope)
        );
    }
    let mut invalid_keytab = original;
    invalid_keytab[13 + client.as_str().len()] = 0;
    assert_eq!(
        borrow_vault_keytab(&client, &invalid_keytab).err(),
        Some(HdfsCredentialError::Keytab(AuthFailure::KeytabFormat))
    );
}

#[test]
fn native_payload_bounds_the_full_keytab_before_encoding() {
    use zeroize::Zeroizing;

    let client = configured_client();
    let mut raw = keytab(&[entry(17, 16)]);
    raw.resize(MAX_HDFS_KEYTAB_BYTES, 0);
    let credential = NativeHdfsCredential::new(&client, Zeroizing::new(raw.clone())).unwrap();
    let payload = credential.into_vault_payload().unwrap();
    assert_eq!(
        borrow_vault_keytab(&client, &payload)
            .unwrap()
            .keytab()
            .len(),
        MAX_HDFS_KEYTAB_BYTES
    );
    raw.push(0);
    assert_eq!(
        NativeHdfsCredential::new(&client, Zeroizing::new(raw)).err(),
        Some(HdfsCredentialError::Keytab(AuthFailure::KeytabFormat))
    );
}
