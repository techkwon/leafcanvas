#![allow(clippy::unwrap_used)]
use lc_container::Package;
use lc_edit::EditOp;
use std::path::Path;
#[test]
fn core_refuses_every_non_spreadsheet_edit_and_keeps_noop_l0() {
    let bytes = lc_fixtures::other_kinds::build().unwrap();
    let package = Package::open(&bytes).unwrap();
    for ops in [
        vec![EditOp::Move {
            id: 104,
            dx: 0.,
            dy: 0.,
        }],
        vec![EditOp::Delete { id: 104 }],
        vec![EditOp::AddTextBox {
            sheet: 10,
            x: 0.,
            y: 0.,
            w: 20.,
            h: 20.,
            text: "작성".into(),
        }],
    ] {
        assert_eq!(
            lc_edit::plan(&bytes, &package, &ops).unwrap_err().code(),
            "kind-read-only"
        );
        let entries = lc_edit::read_entries(&package, &bytes).unwrap();
        let graph = lc_edit::graph(&entries).unwrap();
        assert_eq!(
            lc_edit::apply(&graph, &ops).unwrap_err().code(),
            "kind-read-only"
        );
        assert_eq!(lc_edit::refusal(&graph, &ops[0]), Some("kind-read-only"));
    }
    let plan = lc_edit::plan(&bytes, &package, &[]).unwrap();
    let mut output = Vec::new();
    plan.save.write(&bytes, &mut output).unwrap();
    assert_eq!(output, bytes);
    let bytes = lc_fixtures::model::build().unwrap();
    let package = Package::open(&bytes).unwrap();
    assert_eq!(
        lc_edit::plan_with_path(
            &bytes,
            &package,
            &[EditOp::Delete { id: 101 }],
            Path::new("authored.pages")
        )
        .unwrap_err()
        .code(),
        "kind-read-only"
    );
}
