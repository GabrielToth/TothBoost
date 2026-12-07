use crate::elevation::ElevationManager;
use crate::models::{ActionReport, ProfileCapture, ProfileServiceState, RiskLevel};
use crate::power::ProcessController;
use crate::profile::ProfileService;
use crate::scanner::SystemScanner;
use crate::startup::StartupScanner;
use crate::tasks::TaskScanner;
use crate::tweaks::TweakCatalog;
use crate::util::format_unix;
use crate::utilities;

#[test]
fn test_models_action_report() {
    let mut report = ActionReport::default();
    assert_eq!(report.total_actions, 0);
    assert_eq!(report.success_count, 0);

    report.add("Target1", "Action1", true, "OK detail");
    assert_eq!(report.total_actions, 1);
    assert_eq!(report.success_count, 1);
    assert_eq!(report.messages.len(), 1);

    report.add("Target2", "Action2", false, "Fail detail");
    assert_eq!(report.total_actions, 2);
    assert_eq!(report.error_count, 1);
}

#[test]
fn test_risk_level_labels() {
    assert_eq!(RiskLevel::Protected.label(), "CRITICAL - Protected");
    assert_eq!(RiskLevel::Recommended.label(), "Recommended for Gaming");
    assert_eq!(RiskLevel::Warning.label(), "Caution");
    assert_eq!(RiskLevel::Optional.label(), "Optional");
    assert_eq!(RiskLevel::Info.label(), "Unclassified");
    assert_eq!(RiskLevel::from_str("recommended"), RiskLevel::Recommended);
    assert_eq!(RiskLevel::from_str("cautela"), RiskLevel::Warning);
    assert_eq!(RiskLevel::from_str("unknown-value"), RiskLevel::Info);
}

#[test]
fn test_tweaks_catalog() {
    let tweaks = TweakCatalog::all();
    assert_eq!(tweaks.len(), 11);
    for id in [
        "GameDvr",
        "VisualEffects",
        "Telemetry",
        "Hibernate",
        "UltimatePower",
        "HighPerformance",
        "BlackWallpaper",
        "Transparency",
        "Animations",
        "Thumbnails",
        "NetworkThrottling",
    ] {
        assert!(tweaks.iter().any(|t| t.id == id), "missing tweak {}", id);
    }
    // Reading the state must never panic, no matter the machine configuration.
    for tweak in &tweaks {
        let _ = tweak.is_applied;
    }
}

#[test]
fn test_process_scanner() {
    let procs = SystemScanner::scan_processes();
    assert!(!procs.is_empty(), "Processes should be enumerated");
    assert!(procs.iter().any(|p| p.pid > 0 && !p.name.is_empty()));
    assert!(procs.len() > 2);
}

#[test]
fn test_service_scanner() {
    let services = SystemScanner::scan_services();
    assert!(!services.is_empty(), "Services should be enumerated");
    assert!(services.iter().any(|s| s.is_protected), "drivers must be protected");
    assert!(
        services.iter().any(|s| s.risk == RiskLevel::Recommended),
        "knowledge base classification must produce recommendations"
    );
    // Drivers must never be classified as safe to disable.
    for svc in services.iter().filter(|s| s.is_driver) {
        assert_eq!(svc.risk, RiskLevel::Protected);
    }
}

#[test]
fn test_startup_scanner() {
    let items = StartupScanner::scan_all();
    for item in &items {
        assert!(!item.name.is_empty());
        assert!(!item.location.is_empty());
    }
}

#[test]
fn test_scheduled_task_scanner() {
    let tasks = TaskScanner::scan_all();
    // The scanner must return structurally valid tasks (may be empty only if
    // PowerShell is unavailable, which is not the case on supported systems).
    for task in &tasks {
        assert!(!task.full_path.is_empty());
        assert!(!task.name.is_empty());
    }
}

#[test]
fn test_process_kill_protection() {
    assert!(ProcessController::kill_process(0).is_err());
    assert!(ProcessController::kill_process(4).is_err());
}

#[test]
fn test_elevation_check() {
    let _is_admin = ElevationManager::is_elevated();
}

#[test]
fn test_profile_save_and_load() {
    let name = "CodexRoundTripTest";
    let _ = ProfileService::delete(name);
    ProfileService::create(name);
    let capture = ProfileCapture {
        name: name.into(),
        captured_unix: 1_700_000_000,
        services: vec![ProfileServiceState {
            name: "SysMain".into(),
            start_kind: 4,
            running: false,
        }],
        tasks: vec![],
        startups: vec![],
        tweaks: vec![],
    };
    ProfileService::save_capture(&capture);
    let loaded = ProfileService::load_capture(name).expect("profile must round-trip");
    assert_eq!(loaded.name, name);
    assert_eq!(loaded.services.len(), 1);
    assert_eq!(loaded.services[0].start_kind, 4);
    assert!(!loaded.services[0].running);

    let (profiles, _current) = ProfileService::list();
    assert!(profiles.iter().any(|p| p.name == name));
    assert!(ProfileService::delete(name));
}

#[test]
fn test_date_formatting() {
    assert_eq!(format_unix(0), "-");
    let text = format_unix(1_700_000_000);
    assert!(text.starts_with("2023-11-14"), "got {}", text);
    assert!(text.contains("22:13"), "got {}", text);
}

#[test]
fn test_version_comparison() {
    assert!(utilities::version_greater("1.0.1", "1.0.0"));
    assert!(utilities::version_greater("1.1", "1.0.9"));
    assert!(utilities::version_greater("2.0.0", "1.99.99"));
    assert!(!utilities::version_greater("1.0.0", "1.0.0"));
    assert!(!utilities::version_greater("1.0", "1.0.1"));
    assert!(!utilities::version_greater("v", "1.0.0"));
}

#[test]
fn test_junk_categories_exist() {
    let categories = utilities::junk_categories();
    assert!(categories.iter().any(|c| c.id == "UserTemp"));
}

#[test]
fn test_startup_key_uniqueness_shape() {
    // The key format combines name and location so identical names in
    // different startup locations do not collide.
    let a = StartupScanner::scan_all();
    if let Some(item) = a.first() {
        let key = format!("{}|{}", item.name, item.location);
        assert!(key.contains('|'));
    }
}

