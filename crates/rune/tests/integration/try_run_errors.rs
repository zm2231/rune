use rune::*;

fn view(_: &(), _: &mut Cx<()>) -> El { el().size(40.0, 40.0) }

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_headless_output_that_cannot_be_written_is_an_error_not_an_exit() {
    if !rune::render::Gpu::test_adapter_available() { return; }
    let tree = std::env::temp_dir().join(format!("rune-try-run-missing-{}", std::process::id())).join("tree.json");
    let run = App::new(AppSpec::new("try-run-errors", (40.0, 40.0), || (), view))
        .args(["--tree", tree.to_str().unwrap()].map(String::from))
        .try_run();
    let error = run.expect_err("writing into a missing folder fails");
    assert!(error.contains("tree.json"), "the error names the file: {error}");
}

#[test]
fn a_bad_tooling_argument_is_an_error_not_an_exit() {
    let run = App::new(AppSpec::new("try-run-errors", (40.0, 40.0), || (), view))
        .args(["--snap", "out.png", "--size", "0x10"].map(String::from))
        .try_run();
    assert_eq!(run, Err("--size is WxH, both above 0: 0x10".to_owned()));
}
