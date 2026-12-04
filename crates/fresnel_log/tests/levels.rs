//! Writing the logs to the file, filtered by level.

mod common;

use fresnel_log::InitError;

#[test]
fn writes_the_enabled_levels_to_the_file() {
    let directory = common::empty_directory("levels");
    fresnel_log::init(common::config(&directory)).expect("the logs should start");

    fresnel_log::error!("an error");
    fresnel_log::warn!("a warning");
    fresnel_log::info!("some information");
    fresnel_log::debug!("a debug message");
    fresnel_log::trace!("a trace message");

    let log = common::read_log(&directory);
    assert!(log.contains("game 1.2.3 on fresnel"), "{log}");
    assert!(
        log.contains("ERROR [writes_the_enabled_levels_to_the_file] levels: an error"),
        "{log}"
    );
    assert!(
        log.contains("WARN  [writes_the_enabled_levels_to_the_file] levels: a warning"),
        "{log}"
    );
    assert!(
        log.contains("INFO  [writes_the_enabled_levels_to_the_file] levels: some information"),
        "{log}"
    );
    assert!(!log.contains("a debug message"), "{log}");
    assert!(!log.contains("a trace message"), "{log}");

    let again = fresnel_log::init(common::config(&directory));
    assert!(matches!(again, Err(InitError::AlreadyInitialised)));
}
