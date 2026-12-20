use rm2k::Engine;

#[test]
fn the_default_engine_is_r2k() {
    assert_eq!(Engine::default(), Engine::R2K);
}
