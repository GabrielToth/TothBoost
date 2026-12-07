#![allow(dead_code)]
use crate::models::{
    ProfileCapture, ProfileDocument, ProfileMeta, ProfileServiceState, ProfileStartupState,
    ProfileTaskState, ProfileTweakState, ScheduledTaskItem, ServiceItem, StartupItem, TweakItem,
};
use crate::util::{local_app_data_dir, now_unix, sanitize_filename};
use std::path::PathBuf;

pub struct ProfileService;

impl ProfileService {
    pub fn profiles_dir() -> PathBuf {
        let path = local_app_data_dir().join("Profiles");
        let _ = std::fs::create_dir_all(&path);
        path
    }

    fn meta_path() -> PathBuf {
        Self::profiles_dir().join("profiles.json")
    }

    fn load_meta() -> ProfileDocument {
        std::fs::read_to_string(Self::meta_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save_meta(doc: &ProfileDocument) {
        let _ = std::fs::create_dir_all(Self::profiles_dir());
        if let Ok(json) = serde_json::to_string_pretty(doc) {
            let _ = std::fs::write(Self::meta_path(), json);
        }
    }

    /// Ensures the Default profile exists and returns the metadata document.
    pub fn ensure_default() -> ProfileDocument {
        let mut doc = Self::load_meta();
        if !doc.profiles.iter().any(|p| p.is_default) {
            doc.profiles.push(ProfileMeta {
                name: "Default".into(),
                created_unix: now_unix(),
                host: std::env::var("COMPUTERNAME").unwrap_or_default(),
                is_default: true,
                last_saved_unix: None,
            });
            if doc.current.is_empty() {
                doc.current = "Default".into();
            }
            Self::save_meta(&doc);
        }
        doc
    }

    pub fn list() -> (Vec<ProfileMeta>, String) {
        let doc = Self::ensure_default();
        (doc.profiles, doc.current)
    }

    pub fn exists(name: &str) -> bool {
        let doc = Self::ensure_default();
        doc.profiles.iter().any(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn create(name: &str) -> ProfileMeta {
        let mut doc = Self::ensure_default();
        let clean = sanitize_filename(name);
        if let Some(existing) = doc.profiles.iter().find(|p| p.name.eq_ignore_ascii_case(&clean)) {
            return existing.clone();
        }
        let item = ProfileMeta {
            name: clean.clone(),
            created_unix: now_unix(),
            host: std::env::var("COMPUTERNAME").unwrap_or_default(),
            is_default: false,
            last_saved_unix: None,
        };
        doc.profiles.push(item.clone());
        doc.current = clean;
        Self::save_meta(&doc);
        item
    }

    pub fn select(name: &str) {
        let mut doc = Self::ensure_default();
        if doc.profiles.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
            doc.current = name.to_string();
            Self::save_meta(&doc);
        }
    }

    pub fn mark_saved(name: &str) {
        let mut doc = Self::ensure_default();
        if let Some(profile) = doc.profiles.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
            profile.last_saved_unix = Some(now_unix());
            Self::save_meta(&doc);
        }
    }

    pub fn delete(name: &str) -> bool {
        let mut doc = Self::ensure_default();
        let Some(item) = doc
            .profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name) && !p.is_default)
            .cloned()
        else {
            return false;
        };
        doc.profiles.retain(|p| !p.name.eq_ignore_ascii_case(&item.name));
        if doc.current.eq_ignore_ascii_case(&item.name) {
            doc.current = "Default".into();
        }
        Self::save_meta(&doc);
        let file = Self::profiles_dir().join(format!("{}.json", sanitize_filename(&item.name)));
        let _ = std::fs::remove_file(file);
        true
    }

    pub fn capture_path(name: &str) -> PathBuf {
        Self::profiles_dir().join(format!("{}.json", sanitize_filename(name)))
    }

    pub fn save_capture(capture: &ProfileCapture) {
        let _ = std::fs::create_dir_all(Self::profiles_dir());
        if let Ok(json) = serde_json::to_string_pretty(capture) {
            let _ = std::fs::write(Self::capture_path(&capture.name), json);
        }
    }

    pub fn load_capture(name: &str) -> Option<ProfileCapture> {
        let text = std::fs::read_to_string(Self::capture_path(name)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn capture_from_system(
        name: &str,
        services: &[ServiceItem],
        tasks: &[ScheduledTaskItem],
        startups: &[StartupItem],
        tweaks: &[TweakItem],
    ) -> ProfileCapture {
        ProfileCapture {
            name: name.to_string(),
            captured_unix: now_unix(),
            services: services
                .iter()
                .map(|s| ProfileServiceState {
                    name: s.name.clone(),
                    start_kind: s.start_type,
                    running: s.is_running(),
                })
                .collect(),
            tasks: tasks
                .iter()
                .map(|t| ProfileTaskState {
                    full_path: t.full_path.clone(),
                    enabled: t.is_enabled,
                })
                .collect(),
            startups: startups
                .iter()
                .map(|s| ProfileStartupState {
                    name: s.name.clone(),
                    disabled_by_tothboost: s.disabled_by_tothboost,
                })
                .collect(),
            tweaks: tweaks
                .iter()
                .map(|t| ProfileTweakState {
                    id: t.id.clone(),
                    applied: t.is_applied,
                })
                .collect(),
        }
    }
}
