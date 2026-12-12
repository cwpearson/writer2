use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    tauri_build::build();

    println!("cargo:rustc-env=WRITER_GIT_SHA={}", git_sha());
    println!("cargo:rustc-env=WRITER_BUILD_YEAR={}", current_year());
    // Rebuild when the checked-out commit changes so the reported SHA stays current.
    println!("cargo:rerun-if-changed=../.git/HEAD");
}

fn current_year() -> i64 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds / 86_400;
    civil_year(days)
}

/// Converts days since 1970-01-01 to a Gregorian year.
fn civil_year(days: i64) -> i64 {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let year = year_of_era + era * 400;
    if month_part >= 10 { year + 1 } else { year }
}

fn git_sha() -> String {
    let output = Command::new("git")
        .args(["rev-parse", "--short=8", "HEAD"])
        .current_dir("..")
        .output();
    let Ok(output) = output else {
        return "unknown".into();
    };
    if !output.status.success() {
        return "unknown".into();
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if sha.is_empty() {
        return "unknown".into();
    }

    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir("..")
        .output()
        .map(|output| output.status.success() && !output.stdout.is_empty())
        .unwrap_or(false);

    if dirty { format!("{sha}-dirty") } else { sha }
}
