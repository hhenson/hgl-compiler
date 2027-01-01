//! The checked documents that the SDK harness runs, each with the files that its
//! case reads. `documents.rs` makes a test of each row and compares the files
//! with those that the test copies. `hgl_build_tool` has the same list, by which
//! a change of one of the files starts that case alone (#5379).

/// Calls the macro named by `$rows` with each case, its document and the files:
/// a path from the workspace, or a folder with `/**` for all that is in it.
macro_rules! sdk_documents {
    ($rows:ident) => {
        $rows! {
            the_pricing_example_runs_as_shown: "examples/pricing/README.md" reads ["examples/pricing/**"];
            the_rolling_average_example_runs_as_shown: "examples/rolling-average/README.md" reads ["examples/rolling-average/**"];
            the_positions_example_runs_as_shown: "examples/positions/README.md" reads ["examples/positions/**"];
            the_order_validation_example_runs_as_shown: "examples/order-validation/README.md" reads ["examples/order-validation/**"];
            the_order_side_replay_example_runs_as_shown: "examples/order-side-replay/README.md" reads ["examples/order-side-replay/**"];
            the_order_lifecycle_example_runs_as_shown: "examples/order-lifecycle/README.md" reads ["examples/order-lifecycle/**"];
            the_generic_stats_example_runs_as_shown: "examples/generic-stats/README.md" reads ["examples/generic-stats/**"];
            the_audit_records_example_runs_as_shown: "examples/audit-records/README.md" reads ["examples/audit-records/**"];
            the_trades_and_quotes_example_runs_as_shown: "examples/trades-and-quotes/README.md" reads ["examples/trades-and-quotes/**"];
            the_sized_batches_example_runs_as_shown: "examples/sized-batches/README.md" reads ["examples/sized-batches/**"];
            the_native_symbols_example_runs_as_shown: "examples/native-symbols/README.md" reads ["examples/native-symbols/**"];
            the_backtest_and_live_example_runs_as_shown: "examples/backtest-and-live/README.md" reads ["examples/backtest-and-live/**"];
            the_trading_desk_example_runs_as_shown: "examples/trading-desk/README.md" reads ["examples/trading-desk/**"];
            the_payments_desk_example_runs_as_shown: "examples/payments-desk/README.md" reads ["examples/payments-desk/**"];
            the_weather_station_example_runs_as_shown: "examples/weather-station/README.md" reads ["examples/weather-station/**"];
            the_message_frames_example_runs_as_shown: "examples/message-frames/README.md" reads ["examples/message-frames/**"];
            the_settlement_dates_example_runs_as_shown: "examples/settlement-dates/README.md" reads ["examples/settlement-dates/**"];
            the_venue_link_example_runs_as_shown: "examples/venue-link/README.md" reads ["examples/venue-link/**"];
            the_2026_12_1_release_note_runs_as_shown: "docs/releases/2026.12.1.md" reads ["docs/releases/2026.12.1.md", "docs/releases/2026.12.1/**"];
            the_2026_12_2_release_note_runs_as_shown: "docs/releases/2026.12.2.md" reads ["docs/releases/2026.12.2.md", "docs/releases/2026.12.2/**"];
            the_2026_12_3_release_note_runs_as_shown: "docs/releases/2026.12.3.md" reads ["docs/releases/2026.12.3.md", "docs/releases/2026.12.3/**"];
            the_2026_12_4_release_note_runs_as_shown: "docs/releases/2026.12.4.md" reads ["docs/releases/2026.12.4.md", "docs/releases/2026.12.4/**"];
            the_2026_12_5_release_note_runs_as_shown: "docs/releases/2026.12.5.md" reads ["docs/releases/2026.12.5.md", "docs/releases/2026.12.5/**"];
            the_2026_12_6_release_note_runs_as_shown: "docs/releases/2026.12.6.md" reads ["docs/releases/2026.12.6.md", "docs/releases/2026.12.6/**"];
            the_2026_12_7_release_note_runs_as_shown: "docs/releases/2026.12.7.md" reads ["docs/releases/2026.12.7.md", "docs/releases/2026.12.7/**"];
            the_2026_12_8_release_note_runs_as_shown: "docs/releases/2026.12.8.md" reads ["docs/releases/2026.12.8.md", "docs/releases/2026.12.8/**"];
            the_2026_12_9_release_note_runs_as_shown: "docs/releases/2026.12.9.md" reads ["docs/releases/2026.12.9.md", "docs/releases/2026.12.9/**"];
            the_2026_12_10_release_note_runs_as_shown: "docs/releases/2026.12.10.md" reads ["docs/releases/2026.12.10.md", "docs/releases/2026.12.10/**"];
            the_2026_12_11_release_note_runs_as_shown: "docs/releases/2026.12.11.md" reads ["docs/releases/2026.12.11.md", "docs/releases/2026.12.11/**"];
            the_2026_12_12_release_note_runs_as_shown: "docs/releases/2026.12.12.md" reads ["docs/releases/2026.12.12.md", "docs/releases/2026.12.12/**"];
            the_2026_12_13_release_note_runs_as_shown: "docs/releases/2026.12.13.md" reads ["docs/releases/2026.12.13.md", "docs/releases/2026.12.13/**"];
            the_2026_12_14_release_note_runs_as_shown: "docs/releases/2026.12.14.md" reads ["docs/releases/2026.12.14.md", "docs/releases/2026.12.14/**"];
            the_2026_12_15_release_note_runs_as_shown: "docs/releases/2026.12.15.md" reads ["docs/releases/2026.12.15.md", "docs/releases/2026.12.15/**"];
            the_2026_12_16_release_note_runs_as_shown: "docs/releases/2026.12.16.md" reads ["docs/releases/2026.12.16.md", "docs/releases/2026.12.16/**"];
            the_2026_12_18_release_note_runs_as_shown: "docs/releases/2026.12.18.md" reads ["docs/releases/2026.12.18.md", "docs/releases/2026.12.18/**"];
            the_cheat_sheet_runs_as_shown: "docs/cheat-sheet.md" reads ["docs/cheat-sheet/**"];
        }
    };
}
