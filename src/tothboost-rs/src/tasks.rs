use crate::models::ScheduledTaskItem;
use crate::util::run_powershell;
use serde_json::Value;

pub struct TaskScanner;

impl TaskScanner {
    pub fn scan_all() -> Vec<ScheduledTaskItem> {
        let script = r#"
$tasks = Get-ScheduledTask -ErrorAction SilentlyContinue | ForEach-Object {
  [pscustomobject]@{
    full_path = ($_.TaskPath + $_.TaskName)
    name = $_.TaskName
    author = $_.Author
    enabled = ($_.State -ne 'Disabled')
  }
}
$tasks | ConvertTo-Json -Compress -Depth 3
"#;
        let (exit, output) = run_powershell(script);
        if exit != 0 || output.trim().is_empty() {
            return Vec::new();
        }
        let trimmed = output.trim();
        let start = trimmed.find('[').or_else(|| trimmed.find('{'));
        let Some(start) = start else {
            return Vec::new();
        };
        let json = &trimmed[start..];
        let mut items: Vec<ScheduledTaskItem> = match serde_json::from_str::<Value>(json) {
            Ok(Value::Array(values)) => values.iter().filter_map(parse_task).collect(),
            Ok(value @ Value::Object(_)) => parse_task(&value).into_iter().collect(),
            _ => Vec::new(),
        };
        items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        items.dedup_by(|a, b| a.full_path.eq_ignore_ascii_case(&b.full_path));
        items
    }

    pub fn set_enabled(full_path: &str, enable: bool) -> std::result::Result<(), String> {
        let flag = if enable { "/enable" } else { "/disable" };
        let (exit, output) = crate::util::run_command(
            "schtasks.exe",
            &["/change", "/tn", full_path, flag],
        );
        if exit != 0 {
            return Err(format!("{}: {}", full_path, output.trim()));
        }
        Ok(())
    }
}

fn parse_task(value: &Value) -> Option<ScheduledTaskItem> {
    let full_path = value.get("full_path")?.as_str()?.to_string();
    if full_path.trim().is_empty() {
        return None;
    }
    let name = value
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            full_path
                .trim_end_matches('\\')
                .rsplit('\\')
                .next()
                .unwrap_or(&full_path)
                .to_string()
        });
    Some(ScheduledTaskItem {
        full_path,
        name,
        author: value
            .get("author")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        is_enabled: value.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
    })
}
