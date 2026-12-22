#[path = "../examples/support/server_args.rs"]
mod server_args;

#[test]
fn only_real_examples_require_both_explicit_local_port_and_model_directory() {
    let root = tempfile::tempdir().unwrap();
    let models = root.path().join("시험 모델");
    std::fs::create_dir(&models).unwrap();
    let folder = models.to_str().unwrap();
    let parse = |tokens: &[&str]| server_args::parse(&mut tokens.iter().map(|v| v.to_string()));
    for invalid in [
        vec![],
        vec!["front.png"],
        vec!["--server", "8188"],
        vec!["--models", folder],
        vec!["--server", "0", "--models", folder],
        vec!["--server", "1234", "--models", folder],
        vec!["--server", "host:8188", "--models", folder],
        vec!["--server", "8188", "--models", " "],
        vec!["--server", "8188", "--models", "../other"],
    ] {
        assert!(parse(&invalid).is_err());
    }
    let mut args = ["--server", "8177", "--models", folder, "input.png"]
        .into_iter()
        .map(String::from);
    let target = server_args::parse(&mut args).unwrap();
    assert_eq!(target.comfy_port, 8177);
    assert_eq!(target.model_dir, folder);
    assert!(!target.dedicated_comfy);
    assert_eq!(args.next().as_deref(), Some("input.png"));
}
