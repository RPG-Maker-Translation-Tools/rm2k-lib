use rm2k::{Ctx, Cursor, Engine, NullSink, rpg::TreeMap};

#[test]
fn round_trips_with_an_order_and_an_active_node() {
    let mut tree = TreeMap::defaults(Engine::R2K);
    tree.tree_order = vec![1, 2, 3];
    tree.active_node = 2;

    let mut buf = Vec::new();
    tree.write_inline(&mut buf, Engine::R2K).unwrap();

    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let mut cur = Cursor::new(&buf);
    assert_eq!(TreeMap::read_inline(&mut cur, &mut ctx), tree);
    assert!(cur.is_empty(), "the whole payload must be consumed");
}

#[test]
fn strict_load_aborts_mid_tree_order_without_cascading() {
    // Valid `LcfMapTree` magic, 0 maps, 2 tree_order entries where the first is an overlong varint.
    let mut buf = vec![10u8];
    buf.extend_from_slice(b"LcfMapTree");
    buf.push(0x00); // maps count = 0
    buf.push(0x02); // tree_order count = 2
    buf.extend_from_slice(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]); // overlong varint
    buf.push(0x01); // second entry, never read after strict abort

    let mut sink = rm2k::StrictSink::new();
    let err = rm2k::file::load_tree_map_with(&buf, &mut sink).unwrap_err();
    assert!(matches!(
        err,
        rm2k::ReadError::Strict(d) if d.kind == rm2k::diag::DiagKind::BadVarint
    ));
}

#[test]
fn truncated_tree_order_reports_short_chunk_without_phantom_zero() {
    // 0 maps, tree_order declares 2 entries, only 1 multi-byte varint (129) fits in the remaining 2 bytes.
    let buf = [0x00, 0x02, 0x81, 0x01];
    let mut diag = Vec::new();
    let mut ctx = Ctx::new(Engine::R2K, &mut diag);
    let mut cur = Cursor::new(&buf);
    let tree = TreeMap::read_inline(&mut cur, &mut ctx);
    assert_eq!(tree.tree_order, vec![129]);
    assert!(
        diag.iter().any(|d| d.kind == rm2k::diag::DiagKind::ShortChunk),
        "{diag:?}"
    );
}
