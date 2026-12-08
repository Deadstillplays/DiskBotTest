use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Serialize)]
struct CheckActionReq<'a> {
    cmd: &'a str,
    action: &'a str,
}

#[derive(Deserialize, Debug)]
pub struct CheckActionResp {
    #[allow(dead_code)]
    pub ok: bool,
    pub cheat_detected: bool,
    pub too_short: bool,
}

#[derive(Serialize)]
struct ResolveTurnReq<'a> {
    cmd: &'a str,
    attacker_hp_milli: i64,
    defender_hp_milli: i64,
    attacker_hp_nan: i64,
    defender_hp_nan: i64,
    action: &'a str,
    ai_raw_damage_milli: i64,
    ai_recoil_milli: i64,
    ai_physics_valid: i64,
    ai_cheat_detected: i64,
    ai_nan_detected: i64,
}

#[derive(Deserialize, Debug)]
pub struct ResolveTurnResp {
    #[allow(dead_code)]
    pub ok: bool,
    pub attacker_hp_milli: i64,
    pub defender_hp_milli: i64,
    pub damage_dealt_milli: i64,
    pub recoil_taken_milli: i64,
    pub attacker_dead: bool,
    pub defender_dead: bool,
    pub cheat_detected: bool,
    pub physics_valid: bool,
    pub fatigue_pct: i64,
    pub reason: String,
}

async fn invoke_engine<Req: Serialize, Resp: for<'de> Deserialize<'de>>(
    engine_path: &Path,
    req: &Req,
) -> Result<Resp, String> {
    let mut child = Command::new(engine_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn Atherium backend {:?}: {}", engine_path, e))?;

    let mut payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    payload.push('\n');

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload.as_bytes())
            .await
            .map_err(|e| format!("Failed writing to Atherium stdin: {}", e))?;
        stdin.flush().await.map_err(|e| e.to_string())?;
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Missing Atherium stdout".to_string())?;
    let mut reader = BufReader::new(stdout).lines();
    let line = reader
        .next_line()
        .await
        .map_err(|e| format!("Failed reading Atherium stdout: {}", e))?
        .ok_or_else(|| "Atherium backend returned empty output".to_string())?;

    let status = child.wait().await.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("Atherium backend exited with status {}", status));
    }

    serde_json::from_str::<Resp>(&line)
        .map_err(|e| format!("Invalid JSON from Atherium backend ({}): {}", e, line))
}

pub async fn check_action_fast(engine_path: &Path, action: &str) -> Result<CheckActionResp, String> {
    let req = CheckActionReq {
        cmd: "check_action",
        action,
    };
    invoke_engine(engine_path, &req).await
}

pub async fn resolve_turn(
    engine_path: &Path,
    attacker_hp_milli: i64,
    defender_hp_milli: i64,
    action: &str,
    ai_raw_damage: f64,
    ai_recoil: f64,
    ai_physics_valid: bool,
    ai_cheat_detected: bool,
) -> Result<ResolveTurnResp, String> {
    let nan_detected = if !ai_raw_damage.is_finite() || !ai_recoil.is_finite() {
        1
    } else {
        0
    };

    let raw_milli = if ai_raw_damage.is_finite() {
        (ai_raw_damage * 1000.0).round() as i64
    } else {
        0
    };
    let recoil_milli = if ai_recoil.is_finite() {
        (ai_recoil * 1000.0).round() as i64
    } else {
        0
    };

    let req = ResolveTurnReq {
        cmd: "resolve_turn",
        attacker_hp_milli,
        defender_hp_milli,
        attacker_hp_nan: 0,
        defender_hp_nan: 0,
        action,
        ai_raw_damage_milli: raw_milli,
        ai_recoil_milli: recoil_milli,
        ai_physics_valid: if ai_physics_valid { 1 } else { 0 },
        ai_cheat_detected: if ai_cheat_detected { 1 } else { 0 },
        ai_nan_detected: nan_detected,
    };

    invoke_engine(engine_path, &req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn engine() -> PathBuf {
        PathBuf::from("./backend/fight_engine")
    }

    #[tokio::test]
    async fn test_fast_cheat_detection() {
        let res = check_action_fast(&engine(), "I use instant kill on you")
            .await
            .expect("engine should run");
        assert!(res.ok);
        assert!(res.cheat_detected);
        assert!(!res.too_short);
    }

    #[tokio::test]
    async fn test_normal_turn_and_death() {
        let res = resolve_turn(
            &engine(),
            100_000,
            20_000,
            "I fire a focused plasma bolt with magnetic containment",
            25.0,
            2.0,
            true,
            false,
        )
        .await
        .expect("engine should run");
        assert!(res.ok);
        assert!(!res.cheat_detected);
        assert!(res.defender_dead);
        assert_eq!(res.defender_hp_milli, 0);
        assert_eq!(res.attacker_hp_milli, 98_000);
    }

    #[tokio::test]
    async fn test_nan_damage_rejected() {
        let res = resolve_turn(
            &engine(),
            100_000,
            100_000,
            "I throw a rock",
            f64::NAN,
            0.0,
            true,
            false,
        )
        .await
        .expect("engine should run");
        assert!(res.ok);
        assert_eq!(res.damage_dealt_milli, 0);
        assert_eq!(res.reason, "nan_damage_rejected");
    }
}
