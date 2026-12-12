//! @brief BRL-CAD의 판본별 무보정 실패와 보정한 출력의 경고를 각각 해석한다.

use super::Source;

const DIRECTORY: &str = "/var/tmp/tracewave-brlcad-binary-7460/strict-cases";
const START: &str = "Writing output file [";

/// @brief 입력 경로와 엔티티 수를 각 판본의 표준 출력에 맞춰 확인한다.
pub(super) fn loaded(output: &str, name: &str, source: &Source, attempts: usize) -> bool
{
    let expected = format!("{} instances from STEP file \"{DIRECTORY}/{name}.step\"", source.instances);
    let runs: Vec<_> = output.split("Loaded ").skip(1).collect();
    runs.len() == attempts && runs.iter().all(|run|
    {
        let count = |key: &str, value: usize|
        {
            let mut cells = run.lines().filter_map(|line| line.trim().strip_prefix(key));
            cells.next().is_some_and(|cell| cell.trim_start_matches('.').parse::<usize>() == Ok(value))
                && cells.next().is_none()
        };
        run.lines().next() == Some(expected.as_str())
            && count("Manifold_Solid_Brep", source.solids.len())
            && count("Face_Bound", source.bounds)
    })
}

/// @brief 각 원통면의 루프에 대한 두 접합 진단이 모두 같은 시도에서 나왔는지 확인한다.
fn joins(run: &str, source: &Source) -> bool
{
    let mut found = Vec::new();
    for line in run.lines().filter(|line| line.starts_with("join "))
    {
        let Some((_, value)) = line.split_once("/STEP") else
        {
            return false;
        };
        let Some(id) = value.split_once('/').and_then(|(id, _)| id.parse::<usize>().ok()) else
        {
            return false;
        };
        found.push(id);
    }
    found.sort_unstable();
    found.into_iter().eq(source.cylinders.iter().flat_map(|&id| [id, id]))
}

/// @brief 합집합으로 누락을 가리지 않고 같은 판본의 출력과 고체 ID 전체를 검사한다.
pub(super) fn strict(diagnostics: &str, name: &str, source: &Source) -> bool
{
    let output = format!("{DIRECTORY}/{name}.g] ...no usable geometry was produced");
    let roots = source.solids.iter().map(|id| format!("#{id}(MANIFOLD_SOLID_BREP)")).collect::<Vec<_>>();
    let skipped = format!("Skipped STEP roots ({}): {}", roots.len(), roots.join(" "));
    let runs: Vec<_> = diagnostics.split(START).skip(1).collect();
    if runs.len() != 4 || diagnostics.lines().last() != Some("ERROR: STEP import failed")
    {
        return false;
    }
    for (run, edition) in runs.iter().zip(["ap242e4", "ap242e3", "ap242e2", ""])
    {
        let mut roots = run.lines().filter(|line| line.starts_with("Skipped STEP roots"));
        let retry = run.lines().find(|line| line.starts_with("WARNING: AP242 "));
        if run.lines().next() != Some(output.as_str()) || roots.next() != Some(skipped.as_str())
            || roots.next().is_some() || !run.contains("OpenNURBS structural validation failed")
            || !run.contains("m_type is not outer.") || !joins(run, source)
            || retry.and_then(|line| line.split_ascii_whitespace().nth(2)).unwrap_or("") != edition
        {
            return false;
        }
    }
    true
}

/// @brief 보정 후 외곽 분류 수와 모서리 공차 경고의 대표 루프를 대조한다.
pub(super) fn safe(diagnostics: &str, name: &str, source: &Source) -> Option<usize>
{
    let output = format!("{START}{DIRECTORY}/{name}.safe.g] ...done!");
    let mut files = diagnostics.lines().filter(|line| line.starts_with(START));
    let mut classified = diagnostics.lines().filter(|line| line.contains("classified the only FACE_BOUND loop"));
    if files.next() != Some(output.as_str()) || files.next().is_some()
        || !classified.next()?.ends_with(&format!("(count={})", source.bounds)) || classified.next().is_some()
        || diagnostics.contains("Skipped STEP roots") || diagnostics.contains("error:") || diagnostics.contains("ERROR:")
    {
        return None;
    }
    let mut warnings = diagnostics.lines().filter(|line| line.starts_with("warning:"));
    if source.cylinders.is_empty()
    {
        return warnings.next().is_none().then_some(0);
    }
    let warning = warnings.next()?;
    if !warning.starts_with("warning: EDGE_LOOP: source edge/surface geometry exceeded the declared tolerance;")
        || warnings.next().is_some()
    {
        return None;
    }
    let (id, count) = warning.split_once("[representative=#")?.1.split_once("] (count=")?;
    let id = id.parse::<usize>().ok()?;
    let count = count.strip_suffix(')')?.parse::<usize>().ok()?;
    (source.cylinders.contains(&id) && count == 4).then_some(count)
}
