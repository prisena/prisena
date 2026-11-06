//! Explicit current-source tags only; this fixture is not production currency.
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, IpcSubshare,
    RequestedLayout, ScopeRef,
};
use http::{HeaderMap, HeaderName, HeaderValue};
use std::{
    alloc::Layout,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
#[derive(Default)]
struct Current {
    live: AtomicUsize,
    ipc: AtomicUsize,
    legacy: AtomicUsize,
    control: AtomicUsize,
    map_family: Mutex<Option<[RequestedLayout; 4]>>,
}
struct Owner {
    scope: Arc<Current>,
    live: usize,
    ipc: usize,
}
#[inline(never)]
#[expect(
    clippy::boxed_local,
    reason = "actual payer Box shell precedes original credit"
)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        let owner = unbox(self);
        owner.scope.live.fetch_sub(owner.live, Ordering::SeqCst);
        owner.scope.ipc.fetch_sub(owner.ipc, Ordering::SeqCst);
    }
}
unsafe impl AllocationScope for Current {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        self.legacy.fetch_add(1, Ordering::SeqCst);
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        assert!(
            bytes::native_funding::matches_bytes_layouts(request.actual)
                || http::native_funding::matches_header_map_layouts(request.actual),
            "fixture request is outside the explicit selected source families"
        );
        if http::native_funding::matches_header_map_layouts(request.actual) {
            *self.map_family.lock().unwrap() = Some(request.actual.try_into().unwrap());
        }
        let ipc = request.total_ipc_bytes()?;
        if matches!(request.ipc, IpcCharge::Control) {
            self.control.fetch_add(1, Ordering::SeqCst);
        }
        let live = request
            .actual
            .iter()
            .try_fold(Layout::new::<Owner>().size(), |sum, item| {
                sum.checked_add(item.layout.size()).ok_or(Error::Capacity)
            })?;
        self.live.fetch_add(live, Ordering::SeqCst);
        self.ipc.fetch_add(ipc, Ordering::SeqCst);
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                scope: self,
                live,
                ipc,
            }))
        })
    }
}
#[test]
fn private_map_control_and_actual_header_byte_subshares_stay_explicit_and_alias_owned() {
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    let mut map = HeaderMap::try_with_native_capacity(4, 0, &scope).unwrap();
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    assert_eq!(current.control.load(Ordering::SeqCst), 1);
    let name_bytes = b"x-tagged";
    let name_share = [IpcSubshare {
        layout_index: 0,
        bytes: name_bytes.len(),
    }];
    let name = HeaderName::try_from_native_bytes_request(
        name_bytes,
        &scope,
        IpcCharge::Subshares(&name_share),
    )
    .unwrap();
    let value_bytes = b"exact body-derived bytes";
    let value_share = [IpcSubshare {
        layout_index: 0,
        bytes: value_bytes.len(),
    }];
    let value = HeaderValue::try_from_native_bytes_request(
        value_bytes,
        &scope,
        IpcCharge::Subshares(&value_share),
    )
    .unwrap();
    let alias = value.clone();
    map.try_insert_native(name, value, &scope).unwrap();
    let copy = map.try_clone_native(&scope).unwrap();
    let original_ipc = name_bytes.len() + value_bytes.len();
    assert_eq!(current.ipc.load(Ordering::SeqCst), original_ipc);
    assert_eq!(current.legacy.load(Ordering::SeqCst), 0);
    drop(map);
    assert_eq!(current.ipc.load(Ordering::SeqCst), original_ipc);
    drop(copy);
    assert_eq!(current.ipc.load(Ordering::SeqCst), value_bytes.len());
    drop(alias);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}
#[test]
fn legacy_byte_convenience_cannot_borrow_the_new_current_and_bad_subshare_refuses() {
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    assert!(HeaderValue::try_from_native_bytes(b"unclassified", &scope).is_err());
    assert_eq!(current.legacy.load(Ordering::SeqCst), 1);
    let bad = [IpcSubshare {
        layout_index: 0,
        bytes: 9,
    }];
    assert!(
        HeaderValue::try_from_native_bytes_request(b"x", &scope, IpcCharge::Subshares(&bad))
            .is_err()
    );
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    assert!(
        HeaderValue::from_static("readonly static")
            .native_requested_layouts()
            .unwrap()
            .is_none()
    );
    assert!(
        http::header::CONTENT_TYPE
            .native_requested_layouts()
            .unwrap()
            .is_none()
    );
}

#[test]
fn whole_map_adoption_uses_explicit_field_constructors_and_retains_paid_partial_refusal() {
    // These actual ordinary arrays exist before this test current/source scope.
    let mut old = HeaderMap::with_capacity(8);
    let mut original = HeaderValue::from_bytes(b"old field bytes").unwrap();
    original.set_sensitive(true);
    old.insert("x-old", original);
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    unsafe {
        old.try_adopt_native_with(
            &scope,
            |name, source| {
                let share = [IpcSubshare {
                    layout_index: 0,
                    bytes: name.as_str().len(),
                }];
                name.try_copy_native_request(source, IpcCharge::Subshares(&share))
            },
            |value, source| {
                let share = [IpcSubshare {
                    layout_index: 0,
                    bytes: value.as_bytes().len(),
                }];
                value.try_copy_native_request(source, IpcCharge::Subshares(&share))
            },
        )
        .unwrap();
    }
    assert_eq!(current.legacy.load(Ordering::SeqCst), 0);
    assert_eq!(old["x-old"], "old field bytes");
    assert!(old["x-old"].is_sensitive());
    old.validate_native_scope(&scope).unwrap();
    let copied = old
        .try_copy_native_with(
            &scope,
            |name, source| {
                let share = [IpcSubshare {
                    layout_index: 0,
                    bytes: name.as_str().len(),
                }];
                name.try_copy_native_request(source, IpcCharge::Subshares(&share))
            },
            |value, source| {
                let share = [IpcSubshare {
                    layout_index: 0,
                    bytes: value.as_bytes().len(),
                }];
                value.try_copy_native_request(source, IpcCharge::Subshares(&share))
            },
        )
        .unwrap();
    drop(old);
    assert!(current.ipc.load(Ordering::SeqCst) > 0);
    drop(copied);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);

    let mut refused = HeaderMap::with_capacity(4);
    refused.insert("x-partial", HeaderValue::from_static("still old"));
    let error = unsafe {
        refused.try_adopt_native_with(
            &scope,
            |_, _| Err(http::native_funding::Error::InvalidName),
            |_, _| Err(http::native_funding::Error::InvalidValue),
        )
    };
    assert!(error.is_err());
    assert!(refused.validate_native_scope(&scope).is_err());
    assert!(
        current.live.load(Ordering::SeqCst) > 0,
        "paid map custodian vanished on refusal"
    );
    assert_eq!(refused["x-partial"], "still old");
    drop(refused);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}


#[test]
fn adopted_collision_map_uses_its_one_prepaid_yellow_growth() {
    use std::hash::{Hash, Hasher};
    struct FastHash(u64);
    impl Hasher for FastHash {
        fn finish(&self) -> u64 { self.0 }
        fn write(&mut self, bytes: &[u8]) {
            for byte in bytes {
                self.0 ^= u64::from(*byte);
                self.0 = self.0.wrapping_mul(0x100000001b3);
            }
        }
    }
    // Construct an actual ordinary-origin map. A clone/probe observes the
    // upstream collision-triggered growth without changing this map's state.
    let mut old = HeaderMap::with_capacity(384);
    for index in 0..240 {
        old.insert(
            HeaderName::from_bytes(format!("x-filler-{index}").as_bytes()).unwrap(),
            HeaderValue::from_static("ordinary"),
        );
    }
    let initial_capacity = old.capacity();
    let mut yellow = false;
    for index in 0..100_000 {
        let name = HeaderName::from_bytes(format!("x-collision-{index}").as_bytes()).unwrap();
        let mut hash = FastHash(0xcbf29ce484222325);
        name.hash(&mut hash);
        if hash.finish() & 511 != 0 { continue; }
        old.insert(name, HeaderValue::from_static("ordinary"));
        assert_eq!(old.capacity(), initial_capacity, "fixture passed its first Yellow state");
        let mut probe = old.clone();
        probe.insert("x-actual-next", HeaderValue::from_static("next"));
        if probe.capacity() > old.capacity() && old.len() < old.capacity() {
            yellow = true;
            break;
        }
    }
    assert!(yellow, "fixture did not reach actual upstream Yellow growth");
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    unsafe {
        old.try_adopt_native_with(
            &scope,
            |name, source| {
                let share = [IpcSubshare { layout_index: 0, bytes: name.as_str().len() }];
                name.try_copy_native_request(source, IpcCharge::Subshares(&share))
            },
            |value, source| value.try_copy_native_request(source, IpcCharge::Control),
        ).unwrap();
    }
    let next = HeaderName::try_from_native_bytes_request(
        b"x-actual-next", &scope, IpcCharge::Control,
    ).unwrap();
    let before_control = current.control.load(Ordering::SeqCst);
    old.try_insert_native(next, HeaderValue::from_static("next"), &scope).unwrap();
    assert_eq!(old["x-actual-next"], "next");
    assert_eq!(old.capacity(), initial_capacity * 2);
    assert_eq!(current.control.load(Ordering::SeqCst), before_control + 1);
    old.validate_native_scope(&scope).unwrap();
    drop(old);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
}


#[test]
fn http_map_family_reconstructs_all_private_array_and_invoice_layouts() {
    use http::native_funding::matches_header_map_layouts;
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    let map = HeaderMap::try_with_native_capacity(8, 3, &scope).unwrap();
    let actual = current.map_family.lock().unwrap().unwrap();
    assert!(matches_header_map_layouts(&actual));
    assert!(!bytes::native_funding::matches_bytes_layouts(&actual));
    assert!(!matches_header_map_layouts(&actual[..3]));
    let mut wrong = actual;
    wrong[0].layout = Layout::from_size_align(actual[0].layout.size() - 1, actual[0].layout.align()).unwrap();
    assert!(!matches_header_map_layouts(&wrong));
    wrong = actual;
    wrong[1].layout = Layout::from_size_align(0, actual[1].layout.align()).unwrap();
    assert!(!matches_header_map_layouts(&wrong));
    wrong = actual;
    wrong[2].role = bytes::native_funding::Role::Shared;
    assert!(!matches_header_map_layouts(&wrong));
    wrong = actual;
    wrong[3].layout = Layout::new::<u8>();
    assert!(!matches_header_map_layouts(&wrong));
    assert_eq!(current.legacy.load(Ordering::SeqCst), 0);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    drop(map);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}


#[test]
fn h2_lowercase_name_refuses_normalization_before_the_native_constructor() {
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    for invalid in [b"Uppercase".as_slice(), b"x-bad\0name", b"", b"bad name"] {
        assert!(HeaderName::try_from_native_lowercase_bytes_request(
            invalid, &scope, IpcCharge::Control,
        ).is_err());
    }
    assert_eq!(current.control.load(Ordering::SeqCst), 0);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
    let bytes = b"x-actual-lowercase";
    let shares = [IpcSubshare { layout_index: 0, bytes: bytes.len() }];
    let name = HeaderName::try_from_native_lowercase_bytes_request(
        bytes, &scope, IpcCharge::Subshares(&shares),
    ).unwrap();
    assert_eq!(name.as_str(), "x-actual-lowercase");
    assert_eq!(current.ipc.load(Ordering::SeqCst), bytes.len());
    drop(name);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
}


#[test]
fn method_native_long_backing_preserves_ordinary_identity_hash_and_alias_custody() {
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn hash(method: &http::Method) -> u64 {
        let mut hasher = DefaultHasher::new();
        method.hash(&mut hasher);
        hasher.finish()
    }
    let current = Arc::new(Current::default());
    let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
    let invalid = b"LONG-INVALID METHOD-TOKEN";
    assert!(http::Method::try_from_native_bytes_request(invalid, &scope, IpcCharge::Control).is_err());
    assert_eq!(current.control.load(Ordering::SeqCst), 0);
    let inline = http::Method::try_from_native_bytes_request(b"POST", &scope, IpcCharge::Control).unwrap();
    assert_eq!(inline, http::Method::POST);
    assert!(inline.native_requested_layouts().unwrap().is_none());
    assert_eq!(current.control.load(Ordering::SeqCst), 0);
    let token = b"CUSTOM-LONG-ACTUAL-METHOD";
    let ordinary = http::Method::from_bytes(token).unwrap();
    assert!(ordinary.native_requested_layouts().is_err());
    assert!(ordinary.try_attach_native_scope_request(&scope, IpcCharge::Control).is_err());
    let share = [IpcSubshare { layout_index: 0, bytes: token.len() }];
    let native = http::Method::try_from_native_bytes_request(token, &scope, IpcCharge::Subshares(&share)).unwrap();
    assert_eq!(ordinary, native);
    assert_eq!(hash(&ordinary), hash(&native));
    assert!(bytes::native_funding::matches_bytes_layouts(&native.native_requested_layouts().unwrap().unwrap()));
    let alias = native.clone();
    let copied = ordinary.try_copy_native_request(&scope, IpcCharge::Subshares(&share)).unwrap();
    assert_eq!(copied, native);
    assert_eq!(current.ipc.load(Ordering::SeqCst), token.len() * 2);
    drop(native);
    drop(copied);
    assert_eq!(current.ipc.load(Ordering::SeqCst), token.len());
    drop(alias);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}
