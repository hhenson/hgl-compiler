//! #3531. Exercise only the public codec boundary.
use hgl_net::codec::*;

fn schema(ty: Type<'_>) -> Schema<'_> {
    Schema::new(ty, &[], Settings::default()).unwrap()
}

#[test]
fn open_compares_structure_in_declaration_order() {
    use Type::*;
    let local = schema(Struct(&[(
        "book",
        Dict(&Text, &Struct(&[("bid", I64), ("ask", I64)])),
    )]));
    let rebuilt = schema(Struct(&[(
        "book",
        Dict(&Text, &Struct(&[("bid", I64), ("ask", I64)])),
    )]));
    assert_eq!(local.descriptor(rebuilt.fingerprint()), None);
    for (fields, path, other) in [
        (&[("price", I64), ("ask", I64)][..], "bid", "price"),
        (&[("ask", I64), ("bid", I64)], "bid", "ask"),
        (&[("bid", F64), ("ask", I64)], "bid", "f64"),
        (&[("bid", I64)], "ask", "<missing>"),
        (
            &[("bid", I64), ("ask", I64), ("size", Optional(&I64))],
            "size",
            "optional",
        ),
    ] {
        let row = Struct(fields);
        let book = Dict(&Text, &row);
        let root = [("book", book)];
        let peer = schema(Struct(&root));
        let bytes = peer.descriptor(local.fingerprint()).unwrap();
        let diff = local.compare(bytes).unwrap().unwrap();
        assert_eq!(diff.path, format!("$.book.value.{path}"));
        assert!(diff.remote.contains(other));
        assert!(diff.local.contains("i64") || diff.local == "<missing>");
    }
}

#[test]
fn canonical_fingerprints_and_bounded_fallback() {
    for (ty, expected) in [
        (Type::Bool, 0x7543_44f8_f6f4_b7ec_u64),
        (Type::Text, 0xf4a1_4dec_943f_4897),
        (Type::I64, 0xb274_cbde_d9b1_72b8),
    ] {
        let s = schema(ty);
        assert_eq!(s.fingerprint(), expected.to_be_bytes());
        let bytes = s.descriptor([0; 8]).unwrap();
        assert_eq!(s.compare(bytes), Ok(None));
        for cut in 0..bytes.len() {
            assert!(s.compare(&bytes[..cut]).is_err());
        }
        assert!(s.compare(&[1, 255, 255, 255, 255]).is_err());
        assert!(s.compare(&bytes.repeat(2)).is_err());
    }
}
