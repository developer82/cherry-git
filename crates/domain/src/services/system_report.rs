//! The plain-text system report the About dialog copies for bug reports.

use crate::entities::about::{AppMetadata, SystemInfo};

/// A human-readable report of the application and the computer it runs
/// on, one `Label: value` line each, for pasting into a bug report.
///
/// Only known values are listed. The labels are English on purpose: the
/// report is read by the developers, whatever the interface language. It
/// contains no paths, user names, settings, or credentials.
#[must_use]
pub fn format_system_report(app: &AppMetadata, system: &SystemInfo) -> String {
    let version = app.version.to_string();
    let lines: [(&str, Option<&str>); 11] = [
        ("Application", Some(app.name.as_str())),
        ("Version", Some(version.as_str())),
        ("Build", app.build.number.as_deref()),
        ("Build Date", app.build.date.as_deref()),
        ("Platform", Some(system.os_name.as_str())),
        ("OS Version", system.os_version.as_deref()),
        ("Architecture", Some(system.architecture.as_str())),
        ("Runtime", system.runtime.as_deref()),
        ("Framework", system.framework.as_deref()),
        ("Build Profile", system.build_profile.as_deref()),
        ("Language", system.language.as_deref()),
    ];
    let mut report = String::new();
    for (label, value) in lines {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            continue;
        };
        // One line per value: a stray line break cannot add a fake line.
        let value = value.replace(['\r', '\n'], " ");
        report.push_str(label);
        report.push_str(": ");
        report.push_str(&value);
        report.push('\n');
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::about::BuildInfo;
    use crate::value_objects::app_version::AppVersion;

    fn app(build: BuildInfo) -> AppMetadata {
        AppMetadata {
            name: "Cherry Git".to_owned(),
            version: AppVersion::new(1, 2, 0),
            build,
            copyright_year: "2026".to_owned(),
            developer: "Someone".to_owned(),
        }
    }

    #[test]
    fn the_report_lists_every_known_value() {
        let system = SystemInfo {
            os_name: "macOS".to_owned(),
            os_version: Some("27.0".to_owned()),
            architecture: "aarch64".to_owned(),
            runtime: Some("rustc 1.95.0".to_owned()),
            framework: Some("Slint 1.19.0".to_owned()),
            build_profile: Some("release".to_owned()),
            language: Some("English".to_owned()),
        };
        let report = format_system_report(
            &app(BuildInfo::new(Some("abc1234"), Some("2026-12-05"))),
            &system,
        );
        assert_eq!(
            report,
            "Application: Cherry Git\nVersion: 1.2.0\nBuild: abc1234\n\
             Build Date: 2026-12-05\nPlatform: macOS\nOS Version: 27.0\n\
             Architecture: aarch64\nRuntime: rustc 1.95.0\nFramework: Slint 1.19.0\n\
             Build Profile: release\nLanguage: English\n"
        );
    }

    #[test]
    fn unknown_values_are_left_out() {
        let system = SystemInfo {
            os_name: "Linux".to_owned(),
            os_version: Some("   ".to_owned()),
            architecture: "x86_64".to_owned(),
            ..SystemInfo::default()
        };
        let report = format_system_report(&app(BuildInfo::default()), &system);
        assert_eq!(
            report,
            "Application: Cherry Git\nVersion: 1.2.0\nPlatform: Linux\nArchitecture: x86_64\n"
        );
    }

    #[test]
    fn line_breaks_in_values_cannot_add_lines() {
        let system = SystemInfo {
            os_name: "Linux".to_owned(),
            os_version: Some("Distro\nVersion: 9.9.9".to_owned()),
            architecture: "x86_64".to_owned(),
            ..SystemInfo::default()
        };
        let report = format_system_report(&app(BuildInfo::default()), &system);
        assert!(report.contains("OS Version: Distro Version: 9.9.9\n"));
        assert_eq!(report.lines().count(), 5);
    }
}
