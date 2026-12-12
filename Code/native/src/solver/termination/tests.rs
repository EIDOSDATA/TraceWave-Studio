//! @brief 상한 미만 반복 수만으로 성공 처리하지 않고, 급전별 잔류 에너지 근거를 검증한다.

use super::*;
use std::fs;

mod recorded;

const LOG: &str = concat!(
    "Exact-endcriteria: evaluating the end criteria every 158 timestep(s)\r\n",
    "RunFDTD: end-criteria of -40.00dB reached after 3002 timesteps (-42.77dB)\r\n",
    "Time for 3002 iterations with 147108.00 cells : 26.94 sec\r\n"
);
const STATISTICS: &str = "147108\t% number of cells\r\n3002\t% number of iterations\r\n";

/// @brief 같은 단계의 시간 요약과 통계가 있어도 중단·미도달·불명확한 감쇠는 완료로 기록하지 않는다.
#[test]
fn pcb_requires_one_positive_matching_energy_stop() -> Result<()>
{
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("openEMS_stats.txt"), STATISTICS)?;
    let check = |log: &str| pcb_column(root.path(), log, 20_000, 0.0001, 1, 12320, 28.7556042);
    let success = check(LOG)?;
    assert_eq!(success, json!({"process_id":12320, "state":"end_criterion_reached",
        "timesteps":3002, "elapsed_seconds":28.7556042}));
    for invalid in [
        LOG.replace("RunFDTD:", "생략:"),
        LOG.replace("Exact-endcriteria:", "생략:"),
        LOG.replace("-40.00dB", "-30.00dB"),
        LOG.replace("-42.77dB", "-39.90dB"),
        LOG.replace("-42.77dB", "-NaNdB"),
        LOG.replace("after 3002", "after 3001"),
        LOG.replace("for 3002", "for 0"),
        format!("{LOG}Time for 3002 iterations with 147108 cells : 26 sec\n"),
        format!("{LOG}RunFDTD: end-criteria of -40.00dB reached after 3002 timesteps (-42.77dB)\n"),
        format!("{LOG}CheckAbortCond: Aborting simulation\n"),
    ]
    {
        assert!(matches!(check(&invalid), Err(Error::Solver(_))), "{invalid}");
    }
    assert_eq!(check(&LOG.replace("-42.77dB", "-infdB"))?, success);
    assert!(reached(&LOG.replace("-40.00dB", "-23.01dB"), 3002, 0.005).is_some());
    Ok(())
}

/// @brief 두 번째 급전에 다른 반복 통계가 남으면 첫 번째 급전의 성공과 구분한다.
#[test]
fn pcb_checks_the_current_excitation_statistics() -> Result<()>
{
    let first = tempfile::tempdir()?;
    let second = tempfile::tempdir()?;
    fs::write(first.path().join("openEMS_stats.txt"), STATISTICS)?;
    for invalid in [
        "3001\t% number of iterations\n",
        "3002\t% number of cells\n",
        "3002\t% number of iterations\n3002\t% number of iterations\n",
        "3002.5\t% number of iterations\n",
    ]
    {
        fs::write(second.path().join("openEMS_stats.txt"), invalid)?;
        let rejected = pcb_column(second.path(), LOG, 20_000, 0.0001, 2, 22, 1.0);
        assert!(matches!(rejected, Err(Error::Solver(_))));
        assert_eq!(pcb_column(first.path(), LOG, 20_000, 0.0001, 1, 11, 1.0)?["timesteps"], 3002);
    }
    Ok(())
}

/// @brief 상한 도달과 명시적인 미도달 로그의 기존 오류 코드·단계·실행 정보를 유지한다.
#[test]
fn unmet_energy_keeps_the_original_native_diagnostic() -> Result<()>
{
    let root = tempfile::tempdir()?;
    for (steps, reason) in [
        (1000, ""),
        (999, "Max. number of timesteps was reached before the end-criteria\n"),
    ]
    {
        let log = format!("{reason}Time for {steps} iterations with 147108.00 cells : 10.0 sec\n");
        let error = pcb_column(root.path(), &log, 1000, 0.0001, 1, 7004, 11.6377268).unwrap_err();
        let Error::Diagnostic { code, details, .. } = error else
        {
            panic!("잔류 에너지 조건 미도달 진단이 필요합니다.");
        };
        assert_eq!(code, "E_SOLVER");
        assert_eq!(details["native_termination"], json!({
            "state":"energy_threshold_unmet", "excited_port":1, "process_id":7004,
            "timesteps":steps, "max_timesteps":1000, "target_energy_ratio":0.0001, "elapsed_seconds":11.6377268
        }));
    }
    Ok(())
}
