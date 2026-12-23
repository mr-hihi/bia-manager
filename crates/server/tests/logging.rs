use std::fs;
use std::path::Path;

fn log_text_after_one_info_line(log_dir: &Path) -> String {
    let guard = bia_server::logging::init(log_dir).unwrap();
    tracing::info!("Server started for the logging test");
    drop(guard);
    fs::read_dir(log_dir)
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect()
}

fn log_file_names(log_dir: &Path) -> Vec<String> {
    fs::read_dir(log_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn is_dated_log_file_name(name: &str) -> bool {
    name.strip_prefix("bia-manager.")
        .and_then(|rest| rest.strip_suffix(".log"))
        .is_some_and(|date| date.len() == 10 && date.chars().filter(|c| *c == '-').count() == 2)
}

#[test]
fn init_writes_plain_info_lines_to_one_dated_log_file_in_the_folder() {
    let log_dir = tempfile::tempdir().unwrap();
    let log_text = log_text_after_one_info_line(log_dir.path());
    assert!(log_text.contains("INFO logging: Server started for the logging test"));
    assert!(!log_text.contains('\u{1b}'));
    assert_eq!(log_file_names(log_dir.path()).len(), 1);
    assert!(is_dated_log_file_name(&log_file_names(log_dir.path())[0]));
}
