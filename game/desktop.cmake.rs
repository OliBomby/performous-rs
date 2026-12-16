// Generated for the executable after CMake selects the desktop drivers.
const BUILD: performous_core::cli::DesktopBuild = performous_core::cli::DesktopBuild {
    package: r#"@CMAKE_PROJECT_NAME@"#,
    version: r#"@PROJECT_VERSION@"#,
    shared: r#"@SHARE_INSTALL@"#,
    locale: r#"@LOCALE_DIR@"#,
    midi: @rust_midi@,
    webcam: @rust_webcam@,
};
