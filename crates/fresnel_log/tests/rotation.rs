//! Keeping the logs of the previous runs.

mod common;

use std::fs;

const PREVIOUS_RUN: &str = "the previous run";

/// Logs of other games whose names start with the name of the game.
const OTHER_GAMES: [&str; 2] = ["game_editor.log", "game_2.log"];

#[test]
fn keeps_the_logs_of_the_last_runs() {
    let directory = common::empty_directory("rotation");
    fs::write(directory.join("game.log"), PREVIOUS_RUN).expect("the log should be written");
    for day in 1..=6 {
        let old = directory.join(format!("game_2000-01-0{day}_00-00-00-000.log"));
        fs::write(old, "").expect("the old log should be written");
    }
    for other in OTHER_GAMES {
        fs::write(directory.join(other), "").expect("the log should be written");
    }

    fresnel_log::init(common::config(&directory)).expect("the logs should start");

    let mut names: Vec<String> = fs::read_dir(&directory)
        .expect("the folder should be readable")
        .map(|entry| entry.expect("the entry should be readable").file_name())
        .map(|name| name.into_string().expect("the name should be UTF-8"))
        .collect();
    names.sort_unstable();
    let previous: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with("game_") && !OTHER_GAMES.contains(&name.as_str()))
        .collect();
    assert_eq!(previous.len(), 5, "{names:?}");
    assert!(
        !names.iter().any(|name| name.contains("2000-01-01")),
        "{names:?}"
    );
    assert!(
        !names.iter().any(|name| name.contains("2000-01-02")),
        "{names:?}"
    );
    for other in OTHER_GAMES {
        assert!(names.iter().any(|name| name == other), "{names:?}");
    }

    let renamed = previous.last().expect("the previous run should be kept");
    let text = fs::read_to_string(directory.join(renamed)).expect("the log should be readable");
    assert_eq!(text, PREVIOUS_RUN);
    assert!(!common::read_log(&directory).contains(PREVIOUS_RUN));
}
