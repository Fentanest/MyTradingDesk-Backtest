//! One shared YAML exercises graph replay, actual legacy lowering, and LEAN codegen.

#[test]
fn candlestick_u10d_yaml_graph_legacy_codegen_bool() {
    super::candlestick_u10b_tests::assert_candlestick_codegen_bool(
        include_str!("../../../../../contracts/strategy/fixtures/f07-u10d.kis.yaml"),
        include_str!("../../../../../contracts/strategy/fixtures/f07-u10d.json"),
        "three_line_strike",
        "MTD_U10D_BOOL_OUTPUT",
    );
}
